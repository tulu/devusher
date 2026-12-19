use super::*;
use std::time::Duration;

/// An in-memory connection: reads come from `input` in pieces of at most
/// `piece` bytes, writes are recorded.
struct Fake {
    input: Vec<u8>,
    pos: usize,
    piece: usize,
    written: Vec<u8>,
    /// Returned once `input` is used up, instead of end of stream.
    then: Option<io::ErrorKind>,
}

impl Fake {
    fn new(input: &[u8]) -> Fake {
        Fake {
            input: input.to_vec(),
            pos: 0,
            piece: usize::MAX,
            written: Vec::new(),
            then: None,
        }
    }

    fn in_pieces(mut self, piece: usize) -> Fake {
        self.piece = piece;
        self
    }
}

impl Read for Fake {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = &self.input[self.pos..];
        if left.is_empty() {
            if let Some(kind) = self.then {
                return Err(io::Error::from(kind));
            }
        }
        let count = left.len().min(buf.len()).min(self.piece);
        buf[..count].copy_from_slice(&left[..count]);
        self.pos += count;
        Ok(count)
    }
}

impl Write for Fake {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.written.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

fn read(input: &[u8], until: Until) -> Result<Response, Error> {
    read_response(&mut Fake::new(input), until, soon())
}

fn body(input: &[u8]) -> Result<Vec<u8>, Error> {
    read(input, Until::Body).map(|response| response.body)
}

#[test]
fn status_line() {
    assert_eq!(parse_status_line(b"HTTP/1.1 200 OK"), Ok(200));
    assert_eq!(parse_status_line(b"HTTP/1.0 404 Not Found"), Ok(404));
    assert_eq!(parse_status_line(b"HTTP/1.1 503"), Ok(503));
    assert_eq!(parse_status_line(b"HTTP/1.1 302 "), Ok(302));
    assert_eq!(parse_status_line(b"HTTP/1.1 100 Continue"), Ok(100));
}

#[test]
fn bad_status_lines() {
    for line in [
        &b""[..],
        b"garbage",
        b"HTTP/2 200 OK",
        b"HTTP/1.1",
        b"HTTP/1.1 ",
        b"HTTP/1.1 20",
        b"HTTP/1.1 2000 OK",
        b"HTTP/1.1 20x OK",
        b"HTTP/1.1 099 Low",
        b"HTTP/1.1 600 High",
        b"HTTP/1.x 200 OK",
        b"http/1.1 200 OK",
        b"HTTP/1.1  200 OK",
        b"SSH-2.0-OpenSSH_9.0",
    ] {
        assert_eq!(
            parse_status_line(line),
            Err(Error::Malformed),
            "{:?}",
            String::from_utf8_lossy(line)
        );
    }
}

#[test]
fn header_lines() {
    assert_eq!(
        parse_header_line(b"Content-Length: 12"),
        Ok(("content-length".into(), "12".into()))
    );
    assert_eq!(
        parse_header_line(b"X-Empty:"),
        Ok(("x-empty".into(), String::new()))
    );
    assert_eq!(
        parse_header_line(b"Location:  http://a:1/b  "),
        Ok(("location".into(), "http://a:1/b".into()))
    );
    for line in [
        &b"no colon"[..],
        b": no name",
        b"Bad Name: x",
        b" folded: x",
    ] {
        assert_eq!(parse_header_line(line), Err(Error::Malformed));
    }
}

fn headers(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect()
}

#[test]
fn body_framing() {
    assert_eq!(framing(200, &[]), Ok(Framing::UntilClose));
    assert_eq!(
        framing(200, &headers(&[("content-length", "5")])),
        Ok(Framing::Length(5))
    );
    assert_eq!(
        framing(200, &headers(&[("transfer-encoding", "chunked")])),
        Ok(Framing::Chunked)
    );
    assert_eq!(
        framing(
            200,
            &headers(&[
                ("content-length", "5"),
                ("transfer-encoding", "gzip, Chunked")
            ])
        ),
        Ok(Framing::Chunked)
    );
    for status in [101, 204, 304] {
        assert_eq!(
            framing(status, &headers(&[("content-length", "5")])),
            Ok(Framing::Empty)
        );
    }
    for bad in ["", "-1", "1 2", "0x10"] {
        assert_eq!(
            framing(200, &headers(&[("content-length", bad)])),
            Err(Error::Malformed),
            "{bad:?}"
        );
    }
    assert_eq!(
        framing(
            200,
            &headers(&[("content-length", "1"), ("content-length", "2")])
        ),
        Err(Error::Malformed)
    );
    assert_eq!(
        framing(
            200,
            &headers(&[("content-length", "1"), ("content-length", "1")])
        ),
        Ok(Framing::Length(1))
    );
    assert_eq!(
        framing(200, &headers(&[("content-length", "262145")])),
        Err(Error::TooLarge)
    );
    assert_eq!(
        framing(
            200,
            &headers(&[("content-length", "99999999999999999999999")])
        ),
        Err(Error::TooLarge)
    );
}

#[test]
fn chunk_sizes() {
    assert_eq!(parse_chunk_size(b"0"), Ok(0));
    assert_eq!(parse_chunk_size(b"1a"), Ok(26));
    assert_eq!(parse_chunk_size(b"FF;name=value"), Ok(255));
    assert_eq!(parse_chunk_size(b"10 "), Ok(16));
    assert_eq!(parse_chunk_size(b"0000000000000004"), Ok(4));
    assert_eq!(parse_chunk_size(b""), Err(Error::Malformed));
    assert_eq!(parse_chunk_size(b"xyz"), Err(Error::Malformed));
    assert_eq!(parse_chunk_size(b"-1"), Err(Error::Malformed));
    assert_eq!(parse_chunk_size(b"123456789"), Err(Error::TooLarge));
}

#[test]
fn the_request_is_a_plain_get_with_connection_close() {
    let mut fake = Fake::new(b"HTTP/1.1 204 No Content\r\n\r\n");
    let response = get(
        &mut fake,
        "127.0.0.1:8101",
        "/health?full=1",
        Until::Body,
        soon(),
    )
    .unwrap();
    assert_eq!(response.status, 204);
    let request = String::from_utf8(fake.written).unwrap();
    assert!(
        request.starts_with("GET /health?full=1 HTTP/1.1\r\nHost: 127.0.0.1:8101\r\n"),
        "{request}"
    );
    assert!(request.contains("\r\nConnection: close\r\n"), "{request}");
    assert!(request.ends_with("\r\n\r\n"), "{request}");
}

#[test]
fn requests_cannot_inject_headers() {
    for (host, path) in [
        ("localhost", "/a b"),
        ("localhost", "/a\r\nX-Evil: 1"),
        ("local\nhost", "/"),
        ("", "/"),
        ("localhost", ""),
        ("localhost", "/é"),
    ] {
        assert_eq!(
            request_bytes(host, path),
            Err(Error::Malformed),
            "{host:?} {path:?}"
        );
    }
}

#[test]
fn status_line_only_reads_nothing_else() {
    let response = read(
        b"HTTP/1.1 500 Oops\r\nContent-Length: 2\r\n\r\nhi",
        Until::StatusLine,
    );
    assert_eq!(
        response,
        Ok(Response {
            status: 500,
            headers: Vec::new(),
            body: Vec::new()
        })
    );
    // Whatever follows the status line does not matter.
    assert_eq!(
        read(b"HTTP/1.1 200 OK\r\n\x00\xff garbage", Until::StatusLine).map(|r| r.status),
        Ok(200)
    );
}

#[test]
fn content_length_body() {
    let response = read(
        b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 7\r\n\r\n{\"a\":1}extra",
        Until::Body,
    )
    .unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(response.body, b"{\"a\":1}");
    assert_eq!(
        response.headers,
        headers(&[
            ("content-type", "application/json"),
            ("content-length", "7")
        ])
    );
}

#[test]
fn chunked_body_with_extensions_and_trailers() {
    assert_eq!(
        body(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4;x=y\r\nWiki\r\n5\r\npedia\r\n0\r\nX-Trailer: 1\r\n\r\n"),
        Ok(b"Wikipedia".to_vec())
    );
}

#[test]
fn chunked_body_read_in_tiny_pieces() {
    let input = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\na\r\n0123456789\r\n3\r\nabc\r\n0\r\n\r\n";
    for piece in [1, 2, 3, 7] {
        let mut fake = Fake::new(input).in_pieces(piece);
        let response = read_response(&mut fake, Until::Body, soon()).unwrap();
        assert_eq!(response.body, b"0123456789abc", "piece {piece}");
    }
}

#[test]
fn body_until_close() {
    assert_eq!(
        body(b"HTTP/1.0 200 OK\r\nContent-Type: text/plain\r\n\r\nall of it"),
        Ok(b"all of it".to_vec())
    );
    assert_eq!(body(b"HTTP/1.0 200 OK\r\n\r\n"), Ok(Vec::new()));
}

#[test]
fn bare_newlines_are_accepted() {
    assert_eq!(
        body(b"HTTP/1.1 200 OK\nContent-Length: 2\n\nok"),
        Ok(b"ok".to_vec())
    );
}

#[test]
fn truncated_responses() {
    for input in [
        &b""[..],
        b"HTTP/1.1 200",
        b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n",
        b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nshort",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nab",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nab\r\n",
    ] {
        assert_eq!(
            body(input),
            Err(Error::Truncated),
            "{:?}",
            String::from_utf8_lossy(input)
        );
    }
}

#[test]
fn garbage_responses() {
    for input in [
        &b"hello\r\n\r\n"[..],
        b"\x00\x01\x02\xff\xfe\r\n",
        b"HTTP/1.1 200 OK\r\nno colon here\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nabc\r\n0\r\n\r\n",
    ] {
        assert_eq!(
            body(input),
            Err(Error::Malformed),
            "{:?}",
            String::from_utf8_lossy(input)
        );
    }
}

#[test]
fn bodies_above_the_cap_are_rejected() {
    let big = vec![b'x'; MAX_BODY_BYTES + 1];

    let mut until_close = b"HTTP/1.0 200 OK\r\n\r\n".to_vec();
    until_close.extend_from_slice(&big);
    assert_eq!(body(&until_close), Err(Error::TooLarge));

    let mut chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
    for piece in big.chunks(100_000) {
        chunked.extend_from_slice(format!("{:x}\r\n", piece.len()).as_bytes());
        chunked.extend_from_slice(piece);
        chunked.extend_from_slice(b"\r\n");
    }
    chunked.extend_from_slice(b"0\r\n\r\n");
    assert_eq!(body(&chunked), Err(Error::TooLarge));

    let mut exact = b"HTTP/1.0 200 OK\r\n\r\n".to_vec();
    exact.extend_from_slice(&big[1..]);
    assert_eq!(body(&exact).map(|b| b.len()), Ok(MAX_BODY_BYTES));
}

#[test]
fn heads_above_the_cap_are_rejected() {
    let mut endless_header = b"HTTP/1.1 200 OK\r\nX-Big: ".to_vec();
    endless_header.extend(vec![b'a'; MAX_HEAD_BYTES + 1]);
    assert_eq!(body(&endless_header), Err(Error::TooLarge));

    let mut many_headers = b"HTTP/1.1 200 OK\r\n".to_vec();
    for _ in 0..MAX_HEAD_BYTES / 8 {
        many_headers.extend_from_slice(b"X-A: b\r\n");
    }
    many_headers.extend_from_slice(b"\r\n");
    assert_eq!(body(&many_headers), Err(Error::TooLarge));

    let mut endless_status = b"HTTP/1.1 200 ".to_vec();
    endless_status.extend(vec![b'a'; MAX_HEAD_BYTES + 1]);
    assert_eq!(
        read(&endless_status, Until::StatusLine),
        Err(Error::TooLarge)
    );
}

#[test]
fn read_timeouts_and_a_passed_deadline_are_timeouts() {
    for kind in [io::ErrorKind::WouldBlock, io::ErrorKind::TimedOut] {
        let mut fake = Fake::new(b"HTTP/1.1 200 OK\r\n");
        fake.then = Some(kind);
        assert_eq!(
            read_response(&mut fake, Until::Body, soon()),
            Err(Error::Timeout)
        );
    }
    let mut fake = Fake::new(b"HTTP/1.1 200 OK\r\n\r\n");
    assert_eq!(
        read_response(&mut fake, Until::StatusLine, Instant::now()),
        Err(Error::Timeout)
    );
}

#[test]
fn other_read_errors_are_io_errors() {
    let mut fake = Fake::new(b"HTTP/1.1 200 OK\r\n");
    fake.then = Some(io::ErrorKind::ConnectionReset);
    assert_eq!(
        read_response(&mut fake, Until::Body, soon()),
        Err(Error::Io)
    );
}
