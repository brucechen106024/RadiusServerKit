//! SFTP transfers and the self-removing remote staging directory.
use crate::{openssh::openssh, Ssh};
use anyhow::{anyhow, bail, Result};
use rsk_core::capture_deadline;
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
        capture_deadline(
            cmd.args(["-b", "-"]).arg(self.scp_host()),
            line.as_bytes(),
            self.limits.transfer,
        )?
        .ensure("SFTP transfer")?;
        Ok(())
    }
    pub fn upload(&self, local: &Path, remote: &str) -> Result<()> {
        self.transfer(local, remote, true)
    }
    pub fn download(&self, remote: &str, local: &Path) -> Result<()> {
        self.transfer(local, remote, false)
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
