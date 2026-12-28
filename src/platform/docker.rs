//! Default Docker endpoints and connecting to one. Pure candidates live here
//! so every OS can unit-test both orders; each `platform` file re-exports the
//! list that OS uses. Connecting is in the OS files (`socket.rs` on unix).

use std::path::{Path, PathBuf};

use crate::health::DockerEndpoint;

/// Docker Desktop's socket under `home` if that path exists, otherwise
/// `/var/run/docker.sock`. Same rule as the previous `docker_socket`.
#[cfg_attr(windows, allow(dead_code))]
pub fn unix_defaults(home: Option<&Path>) -> Vec<DockerEndpoint> {
    let desktop = home.map(|home| home.join(".docker/run/docker.sock"));
    let path = desktop
        .filter(|path| path.exists())
        .unwrap_or_else(|| PathBuf::from("/var/run/docker.sock"));
    vec![DockerEndpoint::Unix(path)]
}

/// Docker Desktop on Windows: the Linux-engine pipe first, then the default
/// engine pipe. The checker tries them in this order and keeps the first that
/// connects.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn windows_defaults() -> Vec<DockerEndpoint> {
    vec![
        DockerEndpoint::Pipe(r"\\.\pipe\dockerDesktopLinuxEngine".to_string()),
        DockerEndpoint::Pipe(r"\\.\pipe\docker_engine".to_string()),
    ]
}
