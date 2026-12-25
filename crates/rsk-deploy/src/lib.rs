//! Common deployment core for CLI, local Axum and Slint.
use anyhow::{bail, Context, Result};
use rsk_core::{capture, random_hex, sha256_file, Operation, Outcome, SudoAuth, Target};
use rsk_ssh::{Ssh, Stage};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Result<Self> {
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
fn pack(root: &Path, archive: &Path, items: &[&str]) -> Result<()> {
    let mut cmd = Command::new("tar");
    cmd.arg("-czf").arg(archive).arg("-C").arg(root).args(items);
    capture(&mut cmd)?.ensure("pack source")?;
    Ok(())
}
fn send_verified(s: &Stage<'_>, archive: &Path) -> Result<String> {
    let remote = format!("{}/payload.tar.gz", s.path);
    s.ssh.upload(archive, &remote)?;
    let actual = s
        .ssh
        .exec(&["sha256sum", &remote], false)?
        .ensure("remote checksum")?;
    let expected = sha256_file(archive)?;
    if actual.stdout.split_whitespace().next() != Some(expected.as_str()) {
        bail!("Upload hash mismatch");
    }
    s.ssh
        .exec(&["tar", "-xzf", &remote, "-C", &s.path], false)?
        .ensure("remote extract")?;
    Ok(remote)
}
// Hash the exact source and installer files used for this build, independent of Git.
const BUILD_INPUTS: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    "VERSION",
    "crates",
    "apps",
    "webui",
    "scripts/install.sh",
    "scripts/manage.sh",
];
fn collect_files(root: &Path, relative: &Path, files: &mut BTreeMap<String, String>) -> Result<()> {
    let path = root.join(relative);
    let kind = fs::symlink_metadata(&path)
        .with_context(|| format!("Missing build input: {}", relative.display()))?
        .file_type();
    if kind.is_dir() {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            collect_files(root, &relative.join(entry.file_name()), files)?;
        }
    } else if kind.is_file() {
        let name = relative
            .to_str()
            .context("Non-UTF8 build input")?
            .replace('\\', "/");
        files.insert(name, sha256_file(&path)?);
    } else {
        bail!("Unsupported build input: {}", relative.display());
    }
    Ok(())
}
fn source_files(root: &Path) -> Result<BTreeMap<String, String>> {
    let mut files = BTreeMap::new();
    for relative in BUILD_INPUTS {
        collect_files(root, Path::new(relative), &mut files)?;
    }
    Ok(files)
}
fn copy_checked(source: &Path, dest: &Path, hash: &str) -> Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(source, dest)?;
    if sha256_file(dest)? != hash {
        bail!("Source/artifact changed: {}", source.display());
    }
    Ok(())
}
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
    let result = ssh.exec(&["sh", "-c", script, "sh", &stage.path], false)?;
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
        let path = format!("{}/{relative}", stage.path);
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
fn supported_arch(arch: &str) -> Result<()> {
    if arch != "x86_64" {
        bail!("Unsupported Linux architecture: only x86_64 is supported");
    }
    Ok(())
}
// A source checkout must match every captured build input. A product-only ZIP
// has no source tree, so verify its binary/lock/script set against the same manifest.
fn verify_inputs(project: &Path, binaries: &Path, arch: &str) -> Result<serde_json::Value> {
    let manifest: serde_json::Value = serde_json::from_slice(
        &fs::read(binaries.join("manifest.json")).context("Build Linux artifacts first")?,
    )?;
    if manifest["schema_version"].as_u64() != Some(2)
        || manifest["version"].as_str() != Some(rsk_core::VERSION)
        || manifest["arch"].as_str() != Some(arch)
        || !manifest["source_archive_sha256"]
            .as_str()
            .is_some_and(|hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        || fs::read_to_string(project.join("VERSION"))?.trim() != rsk_core::VERSION
    {
        bail!("Artifact identity mismatch; rebuild Linux artifacts");
    }
    let source: BTreeMap<String, String> = serde_json::from_value(manifest["source_files"].clone())
        .context("Invalid source manifest")?;
    if project.join("Cargo.toml").exists()
        || project.join("Cargo.lock").exists()
        || project.join("crates").exists()
        || project.join("apps").exists()
    {
        if source_files(project)? != source {
            bail!("Source tree changed since Linux build; rebuild first");
        }
    }
    for name in ["rsk-server", "rsk-helper", "Cargo.lock"] {
        let hash = sha256_file(&binaries.join(name))?;
        if manifest["sha256"][name].as_str() != Some(hash.as_str()) {
            bail!("Artifact hash mismatch: {name}");
        }
        if name == "Cargo.lock" && source.get(name) != Some(&hash) {
            bail!("Artifact Cargo.lock differs from source manifest");
        }
    }
    for name in ["VERSION", "scripts/install.sh", "scripts/manage.sh"] {
        let hash = sha256_file(&project.join(name))?;
        if source.get(name) != Some(&hash) {
            bail!("Release input changed: {name}");
        }
    }
    Ok(manifest)
}

/// Offline product-packaging check: no SSH or sudo is needed.
pub fn verify_local_release(project: &Path) -> Result<()> {
    verify_inputs(project, &project.join("bin/linux/x86_64"), "x86_64")?;
    Ok(())
}

fn stage_release(project: &Path, ssh: &Ssh) -> Result<(Scratch, String)> {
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
pub fn run_operation(
    target: Target,
    op: Operation,
    project: &Path,
    confirm: bool,
    auth: SudoAuth,
) -> Result<Outcome> {
    if op.needs_confirmation() && !confirm {
        bail!("Explicit confirmation required: {}", op.action());
    }
    auth.check(op)?;
    if op == Operation::BuildLinux {
        return build_linux(target, project, &project.join("bin/linux"));
    }
    let ssh = Ssh::new(target)?;
    match op{
        Operation::Check=>ssh.exec(&["sh","-c","cat /etc/os-release; uname -m; uname -r; df -h /; ss -lntu; command -v apt-get; command -v systemctl"],false),
        Operation::Deploy|Operation::Update=>{
            let (_tmp,archive)=stage_release(project,&ssh)?;let stage=ssh.staging()?;
            send_verified(&stage,Path::new(&archive))?;
            let script=format!("{}/scripts/install.sh",stage.path);
            // install.sh restores the previous release on TERM, so it may be timed out remotely.
            let mut out=ssh.exec_sudo(&["bash",&script,&stage.path],&auth,true)?;
            if matches!(auth,SudoAuth::Interactive){out.stdout="Interactive deployment finished".into();}
            Ok(out)
        }
        _=>{
            let args=["bash","/opt/radiusserverkit/current/scripts/manage.sh",op.action()];
            if op.privileged(){ssh.exec_sudo(&args,&auth,false)}
            else{ssh.exec(&args,false)}
        }
    }
}

#[cfg(test)]
mod arch_tests {
    #[test]
    fn only_x86_64_is_supported() {
        assert!(super::supported_arch("x86_64").is_ok());
        assert!(super::supported_arch("aarch64").is_err());
        assert!(super::supported_arch("").is_err());
    }
}

#[cfg(test)]
mod auth_tests {
    use super::*;
    use rsk_core::SudoPassword;

    fn attempt(op: Operation, confirm: bool) -> String {
        let target = Target {
            host: "192.0.2.1".into(),
            username: "nobody".into(),
            port: 22,
            fingerprint: format!("SHA256:{}", "A".repeat(43)),
        };
        let auth = SudoAuth::Password(SudoPassword::new(b"synthetic".to_vec()).unwrap());
        run_operation(target, op, Path::new("."), confirm, auth)
            .unwrap_err()
            .to_string()
    }
    #[test]
    fn confirmation_is_still_required_with_a_password() {
        assert!(attempt(Operation::Deploy, false).contains("Explicit confirmation required"));
    }
    #[test]
    fn password_is_refused_before_connecting() {
        assert!(attempt(Operation::Status, false).contains("does not use sudo"));
    }
}

#[cfg(test)]
mod manifest_tests {
    use super::*;

    fn fixture(root: &Path) -> Result<PathBuf> {
        for name in [
            "Cargo.toml",
            "Cargo.lock",
            "crates/test.rs",
            "apps/test.rs",
            "webui/test.html",
            "scripts/install.sh",
            "scripts/manage.sh",
        ] {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, name)?;
        }
        fs::write(root.join("VERSION"), rsk_core::VERSION)?;
        let source = source_files(root)?;
        let output = root.join("bin/linux/x86_64");
        fs::create_dir_all(&output)?;
        fs::copy(root.join("Cargo.lock"), output.join("Cargo.lock"))?;
        let mut hashes = BTreeMap::new();
        for name in ["rsk-server", "rsk-helper", "Cargo.lock"] {
            if name != "Cargo.lock" {
                fs::write(output.join(name), name)?;
            }
            hashes.insert(name, sha256_file(&output.join(name))?);
        }
        fs::write(
            output.join("manifest.json"),
            serde_json::to_vec(&serde_json::json!({
                "schema_version":2, "arch":"x86_64", "version":rsk_core::VERSION,
                "source_archive_sha256":"0".repeat(64), "source_files":source, "sha256":hashes
            }))?,
        )?;
        Ok(output)
    }

    #[test]
    fn rejects_changed_source_script_or_lock() -> Result<()> {
        let tmp = Scratch::new()?;
        let output = fixture(&tmp.0)?;
        assert!(verify_inputs(&tmp.0, &output, "x86_64").is_ok());
        fs::write(tmp.0.join("scripts/install.sh"), "changed")?;
        assert!(verify_inputs(&tmp.0, &output, "x86_64").is_err());
        fs::write(tmp.0.join("scripts/install.sh"), "scripts/install.sh")?;
        fs::write(output.join("Cargo.lock"), "changed")?;
        assert!(verify_inputs(&tmp.0, &output, "x86_64").is_err());
        fs::remove_file(tmp.0.join("Cargo.lock"))?;
        assert!(source_files(&tmp.0).is_err());
        Ok(())
    }

    #[test]
    fn product_without_sources_still_checks_scripts_and_binaries() -> Result<()> {
        let tmp = Scratch::new()?;
        let output = fixture(&tmp.0)?;
        for name in ["Cargo.toml", "Cargo.lock"] {
            fs::remove_file(tmp.0.join(name))?;
        }
        for name in ["crates", "apps", "webui"] {
            fs::remove_dir_all(tmp.0.join(name))?;
        }
        assert!(verify_inputs(&tmp.0, &output, "x86_64").is_ok());
        fs::write(tmp.0.join("scripts/manage.sh"), "changed")?;
        assert!(verify_inputs(&tmp.0, &output, "x86_64").is_err());
        fs::write(tmp.0.join("scripts/manage.sh"), "scripts/manage.sh")?;
        fs::write(output.join("rsk-helper"), "changed")?;
        assert!(verify_inputs(&tmp.0, &output, "x86_64").is_err());
        Ok(())
    }
}
