//! SFTP transfers and the self-removing remote staging directory.
use crate::{openssh::openssh, Ssh};
use anyhow::{anyhow, bail, Result};
use rsk_core::capture_input;
use std::path::Path;

impl Ssh {
    fn transfer(&self, local: &Path, remote: &str, upload: bool) -> Result<()> {
        assert_remote_path(remote)?;
        let path = local
            .to_str()
            .ok_or_else(|| anyhow!("Non-UTF8 local path"))?
            .replace('\\', "/");
        if path.contains('"') || path.contains('\n') || path.contains('\r') {
            bail!("Unsafe SFTP path");
        }
        let line = if upload {
            format!("put \"{path}\" {remote}\n")
        } else {
            format!("get {remote} \"{path}\"\n")
        };
        let mut cmd = openssh("sftp")?;
        self.options(&mut cmd, true, true)?;
        capture_input(cmd.args(["-b", "-"]).arg(self.scp_host()), line.as_bytes())?
            .ensure("SFTP transfer")?;
        Ok(())
    }
    pub fn upload(&self, local: &Path, remote: &str) -> Result<()> {
        self.transfer(local, remote, true)
    }
    pub fn download(&self, remote: &str, local: &Path) -> Result<()> {
        self.transfer(local, remote, false)
    }
    pub fn staging(&self) -> Result<Stage<'_>> {
        let out = self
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
        Ok(Stage { ssh: self, path })
    }
}
pub fn assert_remote_path(p: &str) -> Result<()> {
    if !p.starts_with("/tmp/rsk-stage.")
        || p.contains("..")
        || !p
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
    {
        bail!("Unsafe staging path");
    }
    Ok(())
}
/// A remote staging directory, removed on drop. The fields are private so that the removal can
/// only ever target the directory that `Ssh::staging` created and checked.
pub struct Stage<'a> {
    ssh: &'a Ssh,
    path: String,
}
impl<'a> Stage<'a> {
    pub fn ssh(&self) -> &'a Ssh {
        self.ssh
    }
    pub fn path(&self) -> &str {
        &self.path
    }
}
impl Drop for Stage<'_> {
    fn drop(&mut self) {
        let _ = self.ssh.exec(&["rm", "-rf", "--", &self.path], false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_paths_inside_a_staging_directory_are_accepted() {
        assert!(assert_remote_path("/tmp/rsk-stage.abCD1234/file.tar.gz").is_ok());
        for x in [
            "/etc/passwd",
            "/tmp/rsk-stage.x/../etc",
            "/tmp/rsk-stage.x;id",
        ] {
            assert!(assert_remote_path(x).is_err());
        }
    }
}
