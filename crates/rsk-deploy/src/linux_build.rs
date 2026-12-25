//! Building the Linux binaries on the enrolled build host.
use crate::{
    archive::{copy_checked, pack, send_verified, verify_checksum, Scratch},
    manifest::{source_files, supported_arch, BUILD_INPUTS},
};
use anyhow::{bail, Context, Result};
use rsk_core::{random_hex, sha256_file, Outcome};
use rsk_ssh::{staging, Remote};
use std::{collections::BTreeMap, fs, path::Path};

/// `connect` runs only after the local snapshot was taken.
pub(crate) fn build_on<R: Remote>(
    connect: impl FnOnce() -> Result<R>,
    project: &Path,
    out: &Path,
) -> Result<Outcome> {
    // Capture a local snapshot before opening a remote staging session.
    let source = source_files(project)?;
    let tmp = Scratch::new()?;
    let snapshot = tmp.0.join("source");
    for (name, hash) in &source {
        copy_checked(&project.join(name), &snapshot.join(name), hash)?;
    }
    let ssh = connect()?;
    let stage = staging(&ssh)?;
    let archive = tmp.0.join("source.tar.gz");
    pack(&snapshot, &archive, BUILD_INPUTS)?;
    let archive_hash = sha256_file(&archive)?;
    send_verified(&stage, &archive)?;
    // Entire shell program is fixed; stage path is passed as a quoted argument by Ssh.
    let script = r#"set -eu; cd "$1"; export PATH="$HOME/.cargo/bin:$PATH"; export CARGO_TARGET_DIR="$1/target"; command -v cargo >/dev/null || { echo 'BLOCKED: install Rust on the dedicated build host' >&2; exit 2; }; . /etc/os-release; [ "$ID" = ubuntu ] && [ "$VERSION_ID" = 24.04 ] || { echo 'Use Ubuntu 24.04 build baseline' >&2; exit 2; }; [ "$(uname -m)" = x86_64 ] || exit 2; cargo build --locked --release -p rsk-server -p rsk-helper; uname -m"#;
    // Ended on the build host before the local limit, so it never runs on without its stage.
    let limit = ["timeout", "--kill-after=60", "1800"];
    let build = ["sh", "-c", script, "sh", stage.path()];
    let result = ssh.exec_slow(&[&limit[..], &build[..]].concat())?;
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
        check_artifact(name, &expected.stdout, &hash, &source)?;
        hashes.insert(name, hash);
    }
    let manifest = serde_json::json!({
        "schema_version": 2, "version": rsk_core::VERSION, "arch": arch,
        "source_archive_sha256": archive_hash, "source_files": source, "sha256": hashes
    });
    publish(&output, &tmp.0, &hashes, &manifest)?;
    Ok(Outcome {
        exit_code: 0,
        stdout: format!("Build downloaded to {}", output.display()),
        stderr: result.stderr,
    })
}

/// A downloaded file must be what the build host hashed, and built from the locked dependencies.
fn check_artifact(
    name: &str,
    listed: &str,
    hash: &str,
    source: &BTreeMap<String, String>,
) -> Result<()> {
    verify_checksum(listed, hash).with_context(|| format!("Downloaded artifact: {name}"))?;
    if name == "Cargo.lock" && source.get(name).map(String::as_str) != Some(hash) {
        bail!("Remote Cargo.lock does not match the source snapshot");
    }
    Ok(())
}
/// Publishes the manifest last, so that an interrupted copy leaves no valid manifest.
fn publish(
    output: &Path,
    downloaded: &Path,
    hashes: &BTreeMap<&str, String>,
    manifest: &serde_json::Value,
) -> Result<()> {
    fs::create_dir_all(output)?;
    let manifest_path = output.join("manifest.json");
    if manifest_path.exists() {
        fs::remove_file(&manifest_path)?;
    }
    for (name, hash) in hashes {
        copy_checked(&downloaded.join(name), &output.join(name), hash)?;
    }
    let pending = output.join(format!("manifest-{}.tmp", random_hex(8)));
    fs::write(&pending, serde_json::to_vec_pretty(manifest)?)?;
    fs::rename(pending, manifest_path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::tests::fixture;
    use rsk_core::testing::TempDir;
    use rsk_ssh::testing::{FakeRemote, STAGE};

    #[test]
    fn a_download_must_match_the_remote_hash_and_the_locked_dependencies() {
        let hash = "a".repeat(64);
        let source = BTreeMap::from([("Cargo.lock".to_string(), hash.clone())]);
        let listed = format!("{hash}  /tmp/file");
        check_artifact("rsk-server", &listed, &hash, &source).unwrap();
        check_artifact("Cargo.lock", &listed, &hash, &source).unwrap();
        assert!(check_artifact("rsk-server", &listed, &"b".repeat(64), &source).is_err());
        let other = "b".repeat(64);
        assert!(check_artifact("Cargo.lock", &other, &other, &source).is_err());
    }
    #[test]
    fn the_manifest_exists_only_after_every_artifact_was_published() {
        let dir = TempDir::new().unwrap();
        let (downloaded, output) = (dir.path().join("in"), dir.path().join("out"));
        fs::create_dir(&downloaded).unwrap();
        fs::write(downloaded.join("rsk-server"), "bin").unwrap();
        let good = sha256_file(&downloaded.join("rsk-server")).unwrap();
        let manifest = serde_json::json!({"version":"x"});
        let mut hashes = BTreeMap::from([("rsk-server", good)]);
        publish(&output, &downloaded, &hashes, &manifest).unwrap();
        assert!(output.join("manifest.json").is_file());
        hashes.insert("rsk-server", "0".repeat(64));
        assert!(publish(&output, &downloaded, &hashes, &manifest).is_err());
        assert!(
            !output.join("manifest.json").exists(),
            "old manifest must not survive"
        );
    }
    #[test]
    fn one_failed_artifact_leaves_no_manifest() {
        let dir = TempDir::new().unwrap();
        let (downloaded, output) = (dir.path().join("in"), dir.path().join("out"));
        fs::create_dir(&downloaded).unwrap();
        for name in ["rsk-helper", "rsk-server"] {
            fs::write(downloaded.join(name), name).unwrap();
        }
        let good = sha256_file(&downloaded.join("rsk-helper")).unwrap();
        // The first copy succeeds, the second one fails.
        let hashes = BTreeMap::from([("rsk-helper", good), ("rsk-server", "0".repeat(64))]);
        let manifest = serde_json::json!({"version":"x"});
        assert!(publish(&output, &downloaded, &hashes, &manifest).is_err());
        assert!(output.join("rsk-helper").is_file());
        assert!(!output.join("manifest.json").exists());
    }
    /// A project and a build host holding what a successful build leaves behind.
    fn build_host() -> (TempDir, FakeRemote) {
        let dir = TempDir::new().unwrap();
        fixture(dir.path()).unwrap();
        let remote = FakeRemote::new();
        remote.reply("timeout --kill-after=60 1800 sh -c", 0, "x86_64\n");
        let lock = fs::read(dir.path().join("Cargo.lock")).unwrap();
        for (path, content) in [
            ("target/release/rsk-server", b"server".to_vec()),
            ("target/release/rsk-helper", b"helper".to_vec()),
            ("Cargo.lock", lock),
        ] {
            let path = format!("{STAGE}/{path}");
            remote.files.borrow_mut().insert(path, content);
        }
        (dir, remote)
    }
    #[test]
    fn a_build_publishes_what_the_host_built() {
        let (dir, remote) = build_host();
        let out = dir.path().join("out");
        let result = build_on(|| Ok(&remote), dir.path(), &out).unwrap();
        assert_eq!(result.exit_code, 0);
        let build = "cargo build --locked --release -p rsk-server -p rsk-helper;";
        assert!(remote.calls().iter().any(
            |c| // The build host ends it before the local limit does, so that it never outlives its stage.
            c.starts_with("slow timeout --kill-after=60 1800 sh -c") && c.contains(build)
        ));
        assert_eq!(fs::read(out.join("x86_64/rsk-server")).unwrap(), b"server");
        assert!(out.join("x86_64/manifest.json").is_file());
        assert_eq!(
            remote.calls().last().unwrap(),
            &format!("rm -rf -- {STAGE}")
        );
    }
    #[test]
    fn a_failed_build_downloads_nothing() {
        let (dir, _) = build_host();
        let remote = FakeRemote::new();
        remote.reply("timeout --kill-after=60 1800 sh -c", 101, "");
        let out = dir.path().join("out");
        assert_eq!(
            build_on(|| Ok(&remote), dir.path(), &out)
                .unwrap()
                .exit_code,
            101
        );
        assert!(!remote.called("download") && !out.exists());
        assert!(remote.called("rm -rf"));
    }
    #[test]
    fn a_download_that_differs_from_the_host_is_not_published() {
        let (dir, remote) = build_host();
        remote.reply(
            &format!("sha256sum {STAGE}/target/release/rsk-helper"),
            0,
            &"0".repeat(64),
        );
        let out = dir.path().join("out");
        assert!(build_on(|| Ok(&remote), dir.path(), &out).is_err());
        assert!(!out.exists());
    }
    #[test]
    fn the_source_is_snapshotted_before_the_host_is_contacted() {
        let dir = TempDir::new().unwrap();
        let never = || -> Result<FakeRemote> { panic!("connected") };
        assert!(build_on(never, dir.path(), &dir.path().join("out")).is_err());
    }
}
