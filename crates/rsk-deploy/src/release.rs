//! Assembling the release archive from verified artifacts.
use crate::{
    archive::{copy_checked, pack, Scratch},
    manifest::{supported_arch, verify_inputs},
};
use anyhow::{Context, Result};
use rsk_ssh::Ssh;
use std::{fs, path::Path};

pub(crate) fn stage_release(project: &Path, ssh: &Ssh) -> Result<(Scratch, String)> {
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
    fs::create_dir_all(root.join("bin"))?;
    for name in ["rsk-server", "rsk-helper"] {
        let hash = manifest["sha256"][name]
            .as_str()
            .context("Missing artifact hash")?;
        copy_checked(&binaries.join(name), &root.join("bin").join(name), hash)?;
    }
    for name in ["VERSION", "scripts/install.sh", "scripts/manage.sh"] {
        let hash = manifest["source_files"][name]
            .as_str()
            .context("Missing release hash")?;
        copy_checked(&project.join(name), &root.join(name), hash)?;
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
    let archive = tmp.0.join("release.tar.gz");
    pack(
        &root,
        &archive,
        &["VERSION", "bin", "scripts", "Cargo.lock", "manifest.json"],
    )?;
    Ok((tmp, archive.to_string_lossy().into_owned()))
}
