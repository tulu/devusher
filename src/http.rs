//! A tiny HTTP/1.1 client for health checks: one `GET`, `Connection: close`,
//! no redirects, no TLS.
//!
//! Generic over `Read + Write`, so it works on a `TcpStream` as well as on the
//! Docker unix socket. The caller connects and sets the stream's read and
//! write timeouts; every function here also gives up once `deadline` has
//! passed. Errors never panic.

use std::io::{self, Read, Write};
use std::time::Instant;

/// Largest body read, in bytes. Anything bigger is an error.
pub const MAX_BODY_BYTES: usize = 256 * 1024;
/// Largest status line plus headers, in bytes.
pub const MAX_HEAD_BYTES: usize = 64 * 1024;

/// How much of the response to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Until {
    /// The status line only.
    StatusLine,
    /// The status line, the headers and the body (capped at `MAX_BODY_BYTES`).
    Body,
}

/// What was read of a response. `headers` and `body` stay empty with
/// `Until::StatusLine`. Header names are lowercased.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// Why a request failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// Reading or writing failed (connection reset, for example).
    Io,
    /// A read or write timed out, or the deadline passed.
    Timeout,
    /// The connection closed before the response was complete.
    Truncated,
    /// The response is not valid HTTP/1.x, or the request cannot be sent.
    Malformed,
    /// The head or the body is larger than allowed.
    TooLarge,
}

fn io_error(err: &io::Error) -> Error {
    match err.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => Error::Timeout,
        _ => Error::Io,
    }
}

/// Sends `GET <path> HTTP/1.1` to `host` and reads the response up to `until`.
///
/// `host` is the `Host` header value (`host:port`) and `path` the request
/// target; both must be visible ASCII.
pub fn get<S: Read + Write>(
    stream: &mut S,
    host: &str,
    path: &str,
    until: Until,
    deadline: Instant,
) -> Result<Response, Error> {
    let request = request_bytes(host, path)?;
    stream.write_all(&request).map_err(|err| io_error(&err))?;
    stream.flush().map_err(|err| io_error(&err))?;
    read_response(stream, until, deadline)
}

/// The bytes of a `GET` request. Rejects anything that could break the
/// request line or inject a header.
pub fn request_bytes(host: &str, path: &str) -> Result<Vec<u8>, Error> {
    let visible = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_graphic());
    if !visible(host) || !visible(path) {
        return Err(Error::Malformed);
    }
    Ok(format!(
        "GET {path} HTTP/1.1\r\n\
         Host: {host}\r\n\
         User-Agent: devusher/{}\r\n\
         Accept: */*\r\n\
         Connection: close\r\n\
         \r\n",
        env!("CARGO_PKG_VERSION")
    )
    .into_bytes())
}

/// Reads a response from `stream` up to `until`.
pub fn read_response<S: Read>(
    stream: &mut S,
    until: Until,
    deadline: Instant,
) -> Result<Response, Error> {
    let mut reader = Reader::new(stream, deadline);
    let mut head_left = MAX_HEAD_BYTES;

    let status_line = reader.line(&mut head_left)?;
    let status = parse_status_line(&status_line)?;
    let mut response = Response {
        status,
        headers: Vec::new(),
        body: Vec::new(),
    };
    if until == Until::StatusLine {
        return Ok(response);
    }

    loop {
        let line = reader.line(&mut head_left)?;
        if line.is_empty() {
            break;
        }
        response.headers.push(parse_header_line(&line)?);
    }

    response.body = match framing(status, &response.headers)? {
        Framing::Empty => Vec::new(),
        Framing::Length(length) => reader.exact(length)?,
        Framing::Chunked => reader.chunked()?,
        Framing::UntilClose => reader.until_close()?,
    };
    Ok(response)
}

/// Parses `HTTP/1.x <3 digits>[ reason]` (no line ending) into the status code.
pub fn parse_status_line(line: &[u8]) -> Result<u16, Error> {
    let rest = line.strip_prefix(b"HTTP/1.").ok_or(Error::Malformed)?;
    let [minor, b' ', d1, d2, d3, after @ ..] = rest else {
        return Err(Error::Malformed);
    };
    if !minor.is_ascii_digit() || !matches!(after, [] | [b' ', ..]) {
        return Err(Error::Malformed);
    }
    let digits = [*d1, *d2, *d3];
    if !digits.iter().all(u8::is_ascii_digit) {
        return Err(Error::Malformed);
    }
    let status = digits
        .iter()
        .fold(0u16, |acc, digit| acc * 10 + u16::from(digit - b'0'));
    if (100..=599).contains(&status) {
        Ok(status)
    } else {
        Err(Error::Malformed)
    }
}

/// Parses `Name: value` (no line ending). The name is lowercased and the
/// value trimmed.
pub fn parse_header_line(line: &[u8]) -> Result<(String, String), Error> {
    let colon = line
        .iter()
        .position(|&b| b == b':')
        .ok_or(Error::Malformed)?;
    let (name, value) = (&line[..colon], &line[colon + 1..]);
    let is_token = |b: &u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(b);
    if name.is_empty() || !name.iter().all(is_token) {
        return Err(Error::Malformed);
    }
    let name = String::from_utf8_lossy(name).to_ascii_lowercase();
    let value = String::from_utf8_lossy(value).trim().to_string();
    Ok((name, value))
}

/// How the body of a response is delimited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Framing {
    /// 1xx, 204 and 304 responses never have a body.
    Empty,
    Length(usize),
    Chunked,
    UntilClose,
}

/// Decides how the body is delimited: `Transfer-Encoding: chunked` wins over
/// `Content-Length`; without either the body runs until the connection closes.
pub fn framing(status: u16, headers: &[(String, String)]) -> Result<Framing, Error> {
    if status < 200 || status == 204 || status == 304 {
        return Ok(Framing::Empty);
    }
    let chunked = headers
        .iter()
        .filter(|(name, _)| name == "transfer-encoding")
        .flat_map(|(_, value)| value.split(','))
        .next_back()
        .is_some_and(|coding| coding.trim().eq_ignore_ascii_case("chunked"));
    if chunked {
        return Ok(Framing::Chunked);
    }
    let mut length = None;
    for (_, value) in headers.iter().filter(|(name, _)| name == "content-length") {
        if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::Malformed);
        }
        let parsed = value.parse::<u64>().map_err(|_| Error::TooLarge)?;
        if length.is_some_and(|known| known != parsed) {
            return Err(Error::Malformed);
        }
        length = Some(parsed);
    }
    match length {
        Some(length) => usize::try_from(length)
            .ok()
            .filter(|&length| length <= MAX_BODY_BYTES)
            .map(Framing::Length)
            .ok_or(Error::TooLarge),
        None => Ok(Framing::UntilClose),
    }
}

/// Parses a chunk-size line (hex, optional `;extensions`, no line ending).
pub fn parse_chunk_size(line: &[u8]) -> Result<usize, Error> {
    let end = line.iter().position(|&b| b == b';').unwrap_or(line.len());
    let digits = line[..end].trim_ascii();
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_hexdigit) {
        return Err(Error::Malformed);
    }
    let digits = match digits.iter().position(|&b| b != b'0') {
        Some(first) => &digits[first..],
        None => return Ok(0),
    };
    // Eight hex digits (4 GiB) are far above `MAX_BODY_BYTES` already.
    if digits.len() > 8 {
        return Err(Error::TooLarge);
    }
    Ok(digits.iter().fold(0usize, |acc, &b| {
        let value = (b as char).to_digit(16).unwrap_or(0) as usize;
        acc * 16 + value
    }))
}

/// Buffered reading with a deadline.
struct Reader<'a, S> {
    stream: &'a mut S,
    buf: Vec<u8>,
    /// Start of the unread bytes in `buf`.
    pos: usize,
    deadline: Instant,
    eof: bool,
}

impl<'a, S: Read> Reader<'a, S> {
    fn new(stream: &'a mut S, deadline: Instant) -> Self {
        Reader {
            stream,
            buf: Vec::new(),
            pos: 0,
            deadline,
            eof: false,
        }
    }

    fn unread(&self) -> &[u8] {
        &self.buf[self.pos..]
    }

    /// Reads more bytes. Returns false at end of stream.
    fn fill(&mut self) -> Result<bool, Error> {
        if self.eof {
            return Ok(false);
        }
        if Instant::now() >= self.deadline {
            return Err(Error::Timeout);
        }
        if self.pos > 0 {
            self.buf.drain(..self.pos);
            self.pos = 0;
        }
        let mut chunk = [0u8; 8192];
        loop {
            match self.stream.read(&mut chunk) {
                Ok(0) => {
                    self.eof = true;
                    return Ok(false);
                }
                Ok(read) => {
                    self.buf.extend_from_slice(&chunk[..read]);
                    return Ok(true);
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => return Err(io_error(&err)),
            }
        }
    }

    /// Reads one line without its `\r\n` (a bare `\n` is accepted), charging
    /// it to `budget`.
    fn line(&mut self, budget: &mut usize) -> Result<Vec<u8>, Error> {
        loop {
            if let Some(newline) = self.unread().iter().position(|&b| b == b'\n') {
                if newline + 1 > *budget {
                    return Err(Error::TooLarge);
                }
                *budget -= newline + 1;
                let mut line = self.unread()[..newline].to_vec();
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                self.pos += newline + 1;
                return Ok(line);
            }
            if self.unread().len() > *budget {
                return Err(Error::TooLarge);
            }
            if !self.fill()? {
                return Err(Error::Truncated);
            }
        }
    }

    /// Reads exactly `length` bytes.
    fn exact(&mut self, length: usize) -> Result<Vec<u8>, Error> {
        while self.unread().len() < length {
            if !self.fill()? {
                return Err(Error::Truncated);
            }
        }
        let bytes = self.unread()[..length].to_vec();
        self.pos += length;
        Ok(bytes)
    }

    /// Decodes a chunked body, then skips the trailers.
    fn chunked(&mut self) -> Result<Vec<u8>, Error> {
        let mut body = Vec::new();
        let mut line_budget = MAX_HEAD_BYTES;
        loop {
            let size = parse_chunk_size(&self.line(&mut line_budget)?)?;
            if size == 0 {
                break;
            }
            if body.len() + size > MAX_BODY_BYTES {
                return Err(Error::TooLarge);
            }
            body.extend(self.exact(size)?);
            if !self.line(&mut line_budget)?.is_empty() {
                return Err(Error::Malformed);
            }
        }
        while !self.line(&mut line_budget)?.is_empty() {}
        Ok(body)
    }

    /// Reads until the server closes the connection.
    fn until_close(&mut self) -> Result<Vec<u8>, Error> {
        while self.fill()? {
            if self.unread().len() > MAX_BODY_BYTES {
                return Err(Error::TooLarge);
            }
        }
        Ok(self.unread().to_vec())
    }
}

#[cfg(test)]
mod tests;
