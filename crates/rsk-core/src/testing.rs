//! Fixtures shared by the crates' tests. Built only with the `test-support` feature.

use crate::{random_hex, Target};
use anyhow::Result;
use std::{
    fs,
    io::{Read, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::Command,
};

/// A valid profile on a documentation address: nothing answers it.
pub fn target() -> Target {
    Target {
        host: "192.0.2.1".into(),
        username: "nobody".into(),
        port: 22,
        fingerprint: format!("SHA256:{}", "A".repeat(43)),
    }
}

/// A new directory under the system temporary directory, removed on drop.
pub struct TempDir(PathBuf);
impl TempDir {
    pub fn new() -> Result<Self> {
        let path = std::env::temp_dir().join(format!("rsk-test-{}", random_hex(8)));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A platform shell running one fixed script, for tests of process handling.
pub fn shell(windows: &str, unix: &str) -> Command {
    let mut cmd = Command::new(if cfg!(windows) { "cmd" } else { "sh" });
    cmd.args(if cfg!(windows) {
        ["/C", windows]
    } else {
        ["-c", unix]
    });
    cmd
}

/// Sends one raw HTTP request to `host` and returns the status and the whole response. The
/// request must ask for the connection to be closed; `{host}` in it stands for `host`.
pub fn http(host: &str, request: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(host).expect("the test server is listening");
    // A request refused early may be answered before all of it is written.
    let _ = stream.write_all(request.replace("{host}", host).as_bytes());
    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    (response[9..12].parse().expect("a status line"), response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_temporary_directory_is_removed_when_it_goes_out_of_scope() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().to_path_buf();
        std::fs::write(path.join("file"), b"x").unwrap();
        drop(dir);
        assert!(!path.exists());
    }
    #[test]
    fn the_fixture_target_is_valid_and_unroutable() {
        let target = target();
        target.validate().unwrap();
        assert!(
            target.host.starts_with("192.0.2."),
            "documentation range only"
        );
    }
}
