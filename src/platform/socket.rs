//! `connect_unix` for every platform with unix sockets (macOS, Linux and the
//! other unix systems).

use std::io;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use super::Stream;

/// Connects to a unix socket (the Docker daemon, for example).
pub fn connect_unix(path: &Path, timeout: Duration) -> io::Result<Box<dyn Stream>> {
    let stream = UnixStream::connect(path)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    Ok(Box::new(stream))
}
