//! Temporary directories, archives and hash-checked copies and uploads.
use anyhow::{bail, Result};
use rsk_core::{capture, random_hex, sha256_file};
use rsk_ssh::Stage;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub(crate) struct Scratch(pub(crate) PathBuf);
impl Scratch {
    pub(crate) fn new() -> Result<Self> {
        let p = std::env::temp_dir().join(format!("rsk-{}", random_hex(12)));
        fs::create_dir(&p)?;
        Ok(Self(p))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
pub(crate) fn pack(root: &Path, archive: &Path, items: &[&str]) -> Result<()> {
    let mut cmd = Command::new("tar");
    cmd.arg("-czf").arg(archive).arg("-C").arg(root).args(items);
    capture(&mut cmd)?.ensure("pack source")?;
    Ok(())
}
pub(crate) fn send_verified(s: &Stage<'_>, archive: &Path) -> Result<String> {
    let remote = format!("{}/payload.tar.gz", s.path());
    s.ssh().upload(archive, &remote)?;
    let actual = s
        .ssh()
        .exec(&["sha256sum", &remote], false)?
        .ensure("remote checksum")?;
    let expected = sha256_file(archive)?;
    if actual.stdout.split_whitespace().next() != Some(expected.as_str()) {
        bail!("Upload hash mismatch");
    }
    s.ssh()
        .exec(&["tar", "-xzf", &remote, "-C", s.path()], false)?
        .ensure("remote extract")?;
    Ok(remote)
}
pub(crate) fn copy_checked(source: &Path, dest: &Path, hash: &str) -> Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(source, dest)?;
    if sha256_file(dest)? != hash {
        bail!("Source/artifact changed: {}", source.display());
    }
    Ok(())
}
