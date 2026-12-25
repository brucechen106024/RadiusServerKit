//! Assembling the release archive from verified artifacts.
use crate::{
    archive::{copy_checked, pack, Scratch},
    manifest::{release_files, supported_arch, verify_inputs},
};
use anyhow::{Context, Result};
use rsk_ssh::Remote;
use std::{fs, path::Path};

pub(crate) fn stage_release(project: &Path, ssh: &dyn Remote) -> Result<(Scratch, String)> {
    let arch = ssh
        .exec(&["uname", "-m"], false)?
        .ensure("target arch")?
        .stdout
        .trim()
        .to_string();
    supported_arch(&arch)?;
    let binaries = project.join("bin/linux").join(&arch);
    let manifest = verify_inputs(project, &binaries, &arch)?;
    let tmp = Scratch::new()?;
    let root = tmp.0.join("release");
    assemble(project, &binaries, &manifest, &root)?;
    let archive = tmp.0.join("release.tar.gz");
    pack(
        &root,
        &archive,
        &["VERSION", "bin", "scripts", "Cargo.lock", "manifest.json"],
    )?;
    Ok((tmp, archive.to_string_lossy().into_owned()))
}

/// Copies the files of a release into `root`, each checked against the manifest.
fn assemble(
    project: &Path,
    binaries: &Path,
    manifest: &serde_json::Value,
    root: &Path,
) -> Result<()> {
    fs::create_dir_all(root.join("bin"))?;
    for name in ["rsk-server", "rsk-helper"] {
        let hash = manifest["sha256"][name]
            .as_str()
            .context("Missing artifact hash")?;
        copy_checked(&binaries.join(name), &root.join("bin").join(name), hash)?;
    }
    let source: std::collections::BTreeMap<String, String> =
        serde_json::from_value(manifest["source_files"].clone())
            .context("Invalid source manifest")?;
    for (name, hash) in release_files(&source)? {
        let target = root.join(name);
        fs::create_dir_all(target.parent().context("Invalid release path")?)?;
        copy_checked(&project.join(name), &target, hash)?;
    }
    let lock_hash = manifest["sha256"]["Cargo.lock"]
        .as_str()
        .context("Missing lock hash")?;
    copy_checked(
        &binaries.join("Cargo.lock"),
        &root.join("Cargo.lock"),
        lock_hash,
    )?;
    fs::write(
        root.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::tests::fixture;
    use rsk_core::testing::TempDir;

    #[test]
    fn a_release_holds_only_verified_files() {
        let dir = TempDir::new().unwrap();
        let binaries = fixture(dir.path()).unwrap();
        let manifest = verify_inputs(dir.path(), &binaries, "x86_64").unwrap();
        let root = dir.path().join("release");
        assemble(dir.path(), &binaries, &manifest, &root).unwrap();
        for name in [
            "bin/rsk-server",
            "bin/rsk-helper",
            "scripts/install.sh",
            "scripts/manage.sh",
            "scripts/lib/health.sh",
            "scripts/extra/note.sh",
            "VERSION",
            "Cargo.lock",
            "manifest.json",
        ] {
            assert!(root.join(name).is_file(), "{name}");
        }
        fs::write(binaries.join("rsk-server"), "tampered").unwrap();
        assert!(assemble(dir.path(), &binaries, &manifest, &dir.path().join("again")).is_err());
    }
    #[test]
    fn a_file_changed_after_verification_is_not_released() {
        for name in [
            "scripts/lib/health.sh",
            "VERSION",
            "bin/linux/x86_64/Cargo.lock",
        ] {
            let dir = TempDir::new().unwrap();
            let binaries = fixture(dir.path()).unwrap();
            let manifest = verify_inputs(dir.path(), &binaries, "x86_64").unwrap();
            fs::write(dir.path().join(name), "changed").unwrap();
            let root = dir.path().join("release");
            assert!(
                assemble(dir.path(), &binaries, &manifest, &root).is_err(),
                "{name}"
            );
        }
    }
}
