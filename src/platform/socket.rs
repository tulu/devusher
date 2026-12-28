//! `connect_unix` for every platform with unix sockets (macOS, Linux and the
//! other unix systems).

use std::io;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use super::Stream;
use crate::health::DockerEndpoint;

/// Connects to a unix socket (the Docker daemon, for example).
pub fn connect_unix(path: &Path, timeout: Duration) -> io::Result<Box<dyn Stream>> {
    let stream = UnixStream::connect(path)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    Ok(Box::new(stream))
}

/// Connects to `endpoint`. A named-pipe endpoint is not used on unix.
pub fn connect_docker(endpoint: &DockerEndpoint, timeout: Duration) -> io::Result<Box<dyn Stream>> {
    match endpoint {
        DockerEndpoint::Unix(path) => connect_unix(path, timeout),
        DockerEndpoint::Pipe(_) => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "named pipes are not supported on this platform",
        )),
    }
}
