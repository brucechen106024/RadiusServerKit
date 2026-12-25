//! Temporary directories, archives and hash-checked copies and uploads.
use anyhow::{bail, Context, Result};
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
    s.remote().upload(archive, &remote)?;
    let actual = s
        .remote()
        .exec(&["sha256sum", &remote], false)?
        .ensure("remote checksum")?;
    verify_checksum(&actual.stdout, &sha256_file(archive)?).context("Upload")?;
    s.remote()
        .exec(&["tar", "-xzf", &remote, "-C", s.path()], false)?
        .ensure("remote extract")?;
    Ok(remote)
}
/// Checks the output of `sha256sum` against the hash computed locally.
pub(crate) fn verify_checksum(listed: &str, expected: &str) -> Result<()> {
    if listed.split_whitespace().next() != Some(expected) {
        bail!("hash mismatch");
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;
    use rsk_core::testing::TempDir;
    use rsk_ssh::{
        staging,
        testing::{FakeRemote, STAGE},
    };

    #[test]
    fn a_copy_must_have_the_expected_hash() {
        let dir = TempDir::new().unwrap();
        let source = dir.path().join("in");
        fs::write(&source, "content").unwrap();
        let dest = dir.path().join("a/b/out");
        copy_checked(&source, &dest, &sha256_file(&source).unwrap()).unwrap();
        assert_eq!(fs::read_to_string(&dest).unwrap(), "content");
        assert!(copy_checked(&source, &dest, &"0".repeat(64)).is_err());
    }
    #[test]
    fn a_checksum_line_must_match_exactly() {
        let hash = "a".repeat(64);
        assert!(verify_checksum(&format!("{hash}  /tmp/x\n"), &hash).is_ok());
        for wrong in ["", "b  /tmp/x", &format!("x {hash}")] {
            assert!(verify_checksum(wrong, &hash).is_err(), "{wrong}");
        }
    }
    #[test]
    fn scratch_is_removed_and_packed_files_can_be_read_back() {
        let scratch = Scratch::new().unwrap();
        let root = scratch.0.clone();
        fs::write(root.join("item"), "x").unwrap();
        let archive = root.join("out.tar.gz");
        pack(&root, &archive, &["item"]).unwrap();
        let listed = capture(Command::new("tar").arg("-tzf").arg(&archive)).unwrap();
        assert_eq!(listed.stdout.trim(), "item");
        assert!(pack(&root, &archive, &["missing"]).is_err());
        drop(scratch);
        assert!(!root.exists());
    }
    #[test]
    fn an_upload_is_hashed_before_it_is_extracted() {
        let dir = TempDir::new().unwrap();
        let archive = dir.path().join("payload");
        fs::write(&archive, "content").unwrap();
        let remote = FakeRemote::new();
        let stage = staging(&remote).unwrap();
        let file = send_verified(&stage, &archive).unwrap();
        assert_eq!(
            remote.calls()[1..],
            [
                format!("upload {file}"),
                format!("sha256sum {file}"),
                format!("tar -xzf {file} -C {STAGE}"),
            ]
        );
    }
    #[test]
    fn an_upload_that_arrived_changed_is_not_extracted() {
        let dir = TempDir::new().unwrap();
        let archive = dir.path().join("payload");
        fs::write(&archive, "content").unwrap();
        let remote = FakeRemote::new();
        remote.reply("sha256sum", 0, &"0".repeat(64));
        let stage = staging(&remote).unwrap();
        assert!(send_verified(&stage, &archive).is_err());
        assert!(!remote.called("tar"));
    }
}
