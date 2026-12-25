//! Building the Linux binaries on the enrolled build host.
use crate::{
    archive::{copy_checked, pack, send_verified, Scratch},
    manifest::{source_files, supported_arch, BUILD_INPUTS},
};
use anyhow::{bail, Result};
use rsk_core::{random_hex, sha256_file, Outcome, Target};
use rsk_ssh::Ssh;
use std::{collections::BTreeMap, fs, path::Path};

pub fn build_linux(target: Target, project: &Path, out: &Path) -> Result<Outcome> {
    // Capture a local snapshot before opening a remote staging session.
    let source = source_files(project)?;
    let tmp = Scratch::new()?;
    let snapshot = tmp.0.join("source");
    for (name, hash) in &source {
        copy_checked(&project.join(name), &snapshot.join(name), hash)?;
    }
    let ssh = Ssh::new(target)?;
    let stage = ssh.staging()?;
    let archive = tmp.0.join("source.tar.gz");
    pack(&snapshot, &archive, BUILD_INPUTS)?;
    let archive_hash = sha256_file(&archive)?;
    send_verified(&stage, &archive)?;
    // Entire shell program is fixed; stage path is passed as a quoted argument by Ssh.
    let script = r#"set -eu; cd "$1"; export PATH="$HOME/.cargo/bin:$PATH"; export CARGO_TARGET_DIR="$1/target"; command -v cargo >/dev/null || { echo 'BLOCKED: install Rust on the dedicated build host' >&2; exit 2; }; . /etc/os-release; [ "$ID" = ubuntu ] && [ "$VERSION_ID" = 24.04 ] || { echo 'Use Ubuntu 24.04 build baseline' >&2; exit 2; }; [ "$(uname -m)" = x86_64 ] || exit 2; cargo build --locked --release -p rsk-server -p rsk-helper; uname -m"#;
    let result = ssh.exec(&["sh", "-c", script, "sh", stage.path()], false)?;
    if result.exit_code != 0 {
        return Ok(result);
    }
    let arch = result.stdout.lines().last().unwrap_or("").trim();
    supported_arch(arch)?;
    let output = out.join(arch);
    let mut hashes = BTreeMap::new();
    for (name, relative) in [
        ("rsk-server", "target/release/rsk-server"),
        ("rsk-helper", "target/release/rsk-helper"),
        ("Cargo.lock", "Cargo.lock"),
    ] {
        let path = format!("{}/{relative}", stage.path());
        let expected = ssh
            .exec(&["sha256sum", &path], false)?
            .ensure("artifact checksum")?;
        ssh.download(&path, &tmp.0.join(name))?;
        let hash = sha256_file(&tmp.0.join(name))?;
        if expected.stdout.split_whitespace().next() != Some(hash.as_str()) {
            bail!("Downloaded artifact hash mismatch: {name}");
        }
        if name == "Cargo.lock" && source.get(name) != Some(&hash) {
            bail!("Remote Cargo.lock does not match the source snapshot");
        }
        hashes.insert(name, hash);
    }
    // Publish the manifest last; an interrupted copy leaves no valid manifest.
    fs::create_dir_all(&output)?;
    let manifest_path = output.join("manifest.json");
    if manifest_path.exists() {
        fs::remove_file(&manifest_path)?;
    }
    for (name, hash) in &hashes {
        copy_checked(&tmp.0.join(name), &output.join(name), hash)?;
    }
    let manifest = serde_json::json!({
        "schema_version": 2, "version": rsk_core::VERSION, "arch": arch,
        "source_archive_sha256": archive_hash, "source_files": source, "sha256": hashes
    });
    let pending = output.join(format!("manifest-{}.tmp", random_hex(8)));
    fs::write(&pending, serde_json::to_vec_pretty(&manifest)?)?;
    fs::rename(pending, manifest_path)?;
    Ok(Outcome {
        exit_code: 0,
        stdout: format!("Build downloaded to {}", output.display()),
        stderr: result.stderr,
    })
}
