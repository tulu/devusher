//! Named-pipe client for the Docker daemon on Windows.
//!
//! A `File` opened on `\\.\pipe\NAME` has no `set_read_timeout`, so a hung
//! daemon would block the checker thread. The handle is opened with
//! `FILE_FLAG_OVERLAPPED`; each read and write waits on an event only until
//! the deadline, then `CancelIoEx` so the I/O cannot outlive the check.

use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

use windows::core::{HRESULT, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_MODE, OPEN_EXISTING,
    SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::Pipes::WaitNamedPipeW;
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

use super::Stream;

/// `ERROR_IO_PENDING`: the overlapped operation is still running.
const ERROR_IO_PENDING: i32 = 0x8007_03E5_u32 as i32;
/// `ERROR_PIPE_BUSY`: every instance of the pipe is taken.
const ERROR_PIPE_BUSY: i32 = 0x8007_00E7_u32 as i32;
/// `ERROR_BROKEN_PIPE`, `ERROR_PIPE_NOT_CONNECTED`, `ERROR_NO_DATA`.
const ERROR_BROKEN_PIPE: i32 = 0x8007_006D_u32 as i32;
const ERROR_PIPE_NOT_CONNECTED: i32 = 0x8007_00E9_u32 as i32;
const ERROR_NO_DATA: i32 = 0x8007_00E8_u32 as i32;
/// `ERROR_OPERATION_ABORTED` after `CancelIoEx`.
const ERROR_OPERATION_ABORTED: i32 = 0x8007_03E3_u32 as i32;

/// Connects to the named pipe `path` (`\\.\pipe\NAME`). `timeout` is the
/// deadline for the connect and for every later read and write.
pub fn connect_pipe(path: &str, timeout: Duration) -> io::Result<Box<dyn Stream>> {
    let deadline = Instant::now() + timeout;
    let wide = wide(path);
    let handle = open_pipe(&wide, deadline)?;
    // Manual-reset, initially unsignaled: each overlapped wait uses this event.
    let event = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map_err(win_err)?;
    Ok(Box::new(PipeStream {
        handle,
        event,
        deadline,
    }))
}

fn open_pipe(wide: &[u16], deadline: Instant) -> io::Result<HANDLE> {
    loop {
        match create_file(wide) {
            Ok(handle) => return Ok(handle),
            Err(err) if is_code(&err, ERROR_PIPE_BUSY) => {
                let left = remaining_ms(deadline)?;
                // WaitNamedPipe returns 0 on timeout or when the pipe vanished.
                let ok = unsafe { WaitNamedPipeW(PCWSTR(wide.as_ptr()), left) };
                if !ok.as_bool() {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "the Docker named pipe stayed busy",
                    ));
                }
            }
            Err(err) => return Err(win_err(err)),
        }
    }
}

fn create_file(wide: &[u16]) -> windows::core::Result<HANDLE> {
    let access = GENERIC_READ.0 | GENERIC_WRITE.0;
    let flags = FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION;
    unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            access,
            FILE_SHARE_MODE(0),
            None,
            OPEN_EXISTING,
            flags,
            HANDLE::default(),
        )
    }
}

struct PipeStream {
    handle: HANDLE,
    event: HANDLE,
    deadline: Instant,
}

impl PipeStream {
    fn transfer(&self, write: bool, buf: *mut u8, len: u32) -> io::Result<usize> {
        if Instant::now() >= self.deadline {
            return Err(timed_out());
        }
        unsafe { ResetEvent(self.event) }.map_err(win_err)?;
        let mut overlapped = OVERLAPPED {
            hEvent: self.event,
            ..OVERLAPPED::default()
        };
        let mut transferred = 0u32;
        let started = unsafe {
            if write {
                let slice = std::slice::from_raw_parts(buf, len as usize);
                WriteFile(
                    self.handle,
                    Some(slice),
                    Some(&mut transferred),
                    Some(&mut overlapped),
                )
            } else {
                let slice = std::slice::from_raw_parts_mut(buf, len as usize);
                ReadFile(
                    self.handle,
                    Some(slice),
                    Some(&mut transferred),
                    Some(&mut overlapped),
                )
            }
        };
        match started {
            Ok(()) => Ok(transferred as usize),
            Err(err) if is_code(&err, ERROR_IO_PENDING) => self.finish(&overlapped),
            Err(err) if is_eof(&err) => Ok(0),
            Err(err) => Err(win_err(err)),
        }
    }

    fn finish(&self, overlapped: &OVERLAPPED) -> io::Result<usize> {
        let left = remaining_ms(self.deadline).unwrap_or(0);
        let wait = unsafe { WaitForSingleObject(self.event, left) };
        if wait == WAIT_TIMEOUT || Instant::now() >= self.deadline {
            self.cancel_pending(overlapped);
            return Err(timed_out());
        }
        if wait != WAIT_OBJECT_0 {
            // `overlapped` and the caller's buffer go out of scope next, so
            // the pending I/O must finish first (WAIT_FAILED, for example).
            let err = io::Error::last_os_error();
            self.cancel_pending(overlapped);
            return Err(err);
        }
        let mut transferred = 0u32;
        match unsafe { GetOverlappedResult(self.handle, overlapped, &mut transferred, false) } {
            Ok(()) => Ok(transferred as usize),
            Err(err) if is_eof(&err) => Ok(0),
            Err(err) if is_code(&err, ERROR_OPERATION_ABORTED) => Err(timed_out()),
            Err(err) => Err(win_err(err)),
        }
    }

    /// Drops a pending overlapped operation so the kernel is not still
    /// writing into the caller's buffer after `finish` returns.
    fn cancel_pending(&self, overlapped: &OVERLAPPED) {
        let _ = unsafe { CancelIoEx(self.handle, Some(overlapped)) };
        let _ = unsafe { WaitForSingleObject(self.event, 5_000) };
        let mut ignored = 0u32;
        let _ = unsafe { GetOverlappedResult(self.handle, overlapped, &mut ignored, false) };
    }
}

impl Read for PipeStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        self.transfer(false, buf.as_mut_ptr(), len)
    }
}

impl Write for PipeStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        self.transfer(true, buf.as_ptr() as *mut u8, len)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for PipeStream {
    fn drop(&mut self) {
        unsafe {
            let _ = CancelIoEx(self.handle, None);
            let _ = CloseHandle(self.handle);
            let _ = CloseHandle(self.event);
        }
    }
}

fn wide(path: &str) -> Vec<u16> {
    path.encode_utf16().chain(std::iter::once(0)).collect()
}

fn remaining_ms(deadline: Instant) -> io::Result<u32> {
    let left = deadline
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
        .ok_or_else(timed_out)?;
    Ok(u32::try_from(left.as_millis())
        .unwrap_or(u32::MAX - 1)
        .max(1))
}

fn timed_out() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "the Docker named pipe timed out")
}

fn is_code(err: &windows::core::Error, hresult: i32) -> bool {
    err.code() == HRESULT(hresult)
}

fn is_eof(err: &windows::core::Error) -> bool {
    is_code(err, ERROR_BROKEN_PIPE)
        || is_code(err, ERROR_PIPE_NOT_CONNECTED)
        || is_code(err, ERROR_NO_DATA)
}

fn win_err(err: windows::core::Error) -> io::Error {
    let hr = err.code().0 as u32;
    // FACILITY_WIN32 HRESULTs pack the Win32 code in the low 16 bits.
    if hr & 0xFFFF_0000 == 0x8007_0000 {
        io::Error::from_raw_os_error((hr & 0xFFFF) as i32)
    } else {
        io::Error::from_raw_os_error(hr as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::{Arc, Mutex};
    use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };

    fn pipe_name(test: &str) -> String {
        format!(r"\\.\pipe\devusher-{}-{test}", std::process::id())
    }

    fn wide_os(path: &str) -> Vec<u16> {
        std::ffi::OsStr::new(path)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn create_server(path: &str) -> HANDLE {
        let wide = wide_os(path);
        let handle = unsafe {
            CreateNamedPipeW(
                PCWSTR(wide.as_ptr()),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                PIPE_UNLIMITED_INSTANCES,
                4096,
                4096,
                0,
                None,
            )
        };
        assert!(!handle.is_invalid(), "CreateNamedPipeW failed");
        handle
    }

    /// Waits for a client. `ERROR_PIPE_CONNECTED` means the client already
    /// opened the pipe before this call, which is success.
    fn accept(server: HANDLE) {
        const ERROR_PIPE_CONNECTED: i32 = 0x8007_0217_u32 as i32;
        match unsafe { ConnectNamedPipe(server, None) } {
            Ok(()) => {}
            Err(err) if is_code(&err, ERROR_PIPE_CONNECTED) => {}
            Err(err) => panic!("ConnectNamedPipe: {err}"),
        }
    }

    #[test]
    fn missing_pipe_fails_without_waiting() {
        let start = Instant::now();
        let err = match connect_pipe(&pipe_name("missing"), Duration::from_millis(200)) {
            Ok(_) => panic!("missing pipe connected"),
            Err(err) => err,
        };
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert!(
            start.elapsed() < Duration::from_millis(500),
            "{:?}",
            start.elapsed()
        );
    }

    #[test]
    fn echo_roundtrip() {
        let path = pipe_name("echo");
        let server = create_server(&path);
        let server_bits = server.0 as usize;
        let thread = std::thread::spawn(move || {
            let server = HANDLE(server_bits as *mut _);
            accept(server);
            let mut buf = [0u8; 4];
            let mut read = 0u32;
            unsafe { ReadFile(server, Some(&mut buf), Some(&mut read), None) }.unwrap();
            let mut written = 0u32;
            unsafe {
                WriteFile(
                    server,
                    Some(&buf[..read as usize]),
                    Some(&mut written),
                    None,
                )
            }
            .unwrap();
            unsafe {
                let _ = DisconnectNamedPipe(server);
                let _ = CloseHandle(server);
            }
        });
        let mut client = connect_pipe(&path, Duration::from_secs(1)).unwrap();
        client.write_all(b"ping").unwrap();
        let mut buf = [0u8; 4];
        client.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"ping");
        drop(client);
        thread.join().unwrap();
    }

    #[test]
    fn hung_server_read_times_out() {
        let path = pipe_name("hung");
        let server = create_server(&path);
        let server_bits = server.0 as usize;
        let ready = Arc::new(Mutex::new(false));
        let ready2 = ready.clone();
        let thread = std::thread::spawn(move || {
            let server = HANDLE(server_bits as *mut _);
            accept(server);
            *ready2.lock().unwrap() = true;
            std::thread::sleep(Duration::from_secs(3));
            unsafe {
                let _ = DisconnectNamedPipe(server);
                let _ = CloseHandle(server);
            }
        });
        let mut client = connect_pipe(&path, Duration::from_millis(200)).unwrap();
        while !*ready.lock().unwrap() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let start = Instant::now();
        let err = client.read(&mut [0u8; 8]).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert!(
            start.elapsed() < Duration::from_millis(800),
            "{:?}",
            start.elapsed()
        );
        drop(client);
        thread.join().unwrap();
    }
}
