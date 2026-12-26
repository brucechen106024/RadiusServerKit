//! What deployment needs from a remote host, and its self-removing staging directory.
use crate::{assert_remote_path, Ssh};
use anyhow::{anyhow, bail, Result};
use rsk_core::{Outcome, SudoAuth};
use std::path::Path;

/// `Ssh` in the product, `testing::FakeRemote` in tests.
pub trait Remote {
    fn exec(&self, args: &[&str], sudo: bool) -> Result<Outcome>;
    fn exec_sudo(&self, args: &[&str], auth: &SudoAuth, remote_timeout: bool) -> Result<Outcome>;
    /// Like `exec`, for work that takes many minutes.
    fn exec_slow(&self, args: &[&str]) -> Result<Outcome>;
    fn upload(&self, local: &Path, remote: &str) -> Result<()>;
    fn download(&self, remote: &str, local: &Path) -> Result<()>;
}
impl Remote for Ssh {
    fn exec(&self, args: &[&str], sudo: bool) -> Result<Outcome> {
        Ssh::exec(self, args, sudo)
    }
    fn exec_sudo(&self, args: &[&str], auth: &SudoAuth, remote_timeout: bool) -> Result<Outcome> {
        Ssh::exec_sudo(self, args, auth, remote_timeout)
    }
    fn exec_slow(&self, args: &[&str]) -> Result<Outcome> {
        Ssh::exec_slow(self, args)
    }
    fn upload(&self, local: &Path, remote: &str) -> Result<()> {
        Ssh::upload(self, local, remote)
    }
    fn download(&self, remote: &str, local: &Path) -> Result<()> {
        Ssh::download(self, remote, local)
    }
}

impl<T: Remote + ?Sized> Remote for &T {
    fn exec(&self, args: &[&str], sudo: bool) -> Result<Outcome> {
        (**self).exec(args, sudo)
    }
    fn exec_sudo(&self, args: &[&str], auth: &SudoAuth, remote_timeout: bool) -> Result<Outcome> {
        (**self).exec_sudo(args, auth, remote_timeout)
    }
    fn exec_slow(&self, args: &[&str]) -> Result<Outcome> {
        (**self).exec_slow(args)
    }
    fn upload(&self, local: &Path, remote: &str) -> Result<()> {
        (**self).upload(local, remote)
    }
    fn download(&self, remote: &str, local: &Path) -> Result<()> {
        (**self).download(remote, local)
    }
}

/// Creates a staging directory on the remote host.
pub fn staging(remote: &dyn Remote) -> Result<Stage<'_>> {
    let out = remote
        .exec(&["mktemp", "-d", "/tmp/rsk-stage.XXXXXXXX"], false)?
        .ensure("create stage")?;
    let path = out.stdout.trim().to_string();
    assert_remote_path(&path)?;
    let suffix = path
        .strip_prefix("/tmp/rsk-stage.")
        .ok_or_else(|| anyhow!("Invalid stage path"))?;
    if suffix.len() != 8 || !suffix.bytes().all(|x| x.is_ascii_alphanumeric()) {
        bail!("Unexpected stage path");
    }
    Ok(Stage { remote, path })
}
/// A remote staging directory, removed on drop. The fields are private so that the removal can
/// only ever target the directory that `staging` created and checked.
pub struct Stage<'a> {
    remote: &'a dyn Remote,
    path: String,
}
impl<'a> Stage<'a> {
    pub fn remote(&self) -> &'a dyn Remote {
        self.remote
    }
    pub fn path(&self) -> &str {
        &self.path
    }
    /// Leaves the directory on the server, for work there that may still be reading it.
    pub fn keep(self) {
        std::mem::forget(self);
    }
}
impl Drop for Stage<'_> {
    fn drop(&mut self) {
        let _ = self.remote.exec(&["rm", "-rf", "--", &self.path], false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeRemote, STAGE};

    #[test]
    fn a_staging_directory_is_removed_when_it_goes_out_of_scope() {
        let remote = FakeRemote::new();
        let stage = staging(&remote).unwrap();
        assert_eq!(stage.path(), STAGE);
        assert!(!remote.called("rm"));
        drop(stage);
        assert_eq!(
            remote.calls().last().unwrap(),
            &format!("rm -rf -- {STAGE}")
        );
    }
    #[test]
    fn a_failed_removal_is_ignored() {
        let remote = FakeRemote::new();
        remote.reply("rm", 1, "");
        drop(staging(&remote).unwrap());
        assert!(remote.called("rm -rf"));
    }
    #[test]
    fn an_unexpected_staging_path_is_refused_and_never_removed() {
        for path in [
            "/etc",
            "/tmp/rsk-stage.short",
            "/tmp/rsk-stage.abcd1234/..",
            "/tmp/rsk-stage.abc/defg",
        ] {
            let remote = FakeRemote::new();
            remote.reply("mktemp", 0, path);
            assert!(staging(&remote).is_err(), "{path}");
            assert!(!remote.called("rm"), "{path}");
        }
    }
}
