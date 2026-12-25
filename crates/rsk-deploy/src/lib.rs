//! Common deployment core for CLI, local Axum and Slint.
use anyhow::{bail, Context, Result};
use rsk_core::{capture, random_hex, sha256_file, Operation, Outcome, SudoAuth, Target};
use rsk_ssh::{Ssh, Stage};
use std::{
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
pub fn build_linux(target: Target, project: &Path, out: &Path) -> Result<Outcome> {
    let ssh = Ssh::new(target)?;
    let stage = ssh.staging()?;
    let tmp = Scratch::new()?;
    let archive = tmp.0.join("source.tar.gz");
    let mut items = vec!["Cargo.toml", "VERSION", "crates", "apps", "webui"];
    if project.join("Cargo.lock").is_file() {
        items.push("Cargo.lock");
    }
    pack(project, &archive, &items)?;
    send_verified(&stage, &archive)?;
    // Entire shell program is fixed; stage path is passed as a quoted argument by Ssh.
    let script = r#"set -eu; cd "$1"; export PATH="$HOME/.cargo/bin:$PATH"; export CARGO_TARGET_DIR="$1/target"; command -v cargo >/dev/null || { echo 'BLOCKED: install Rust on the dedicated build host' >&2; exit 2; }; . /etc/os-release; [ "$ID" = ubuntu ] && [ "$VERSION_ID" = 24.04 ] || { echo 'Use Ubuntu 24.04 build baseline' >&2; exit 2; }; if [ -f Cargo.lock ]; then cargo build --locked --release -p rsk-server -p rsk-helper; else cargo build --release -p rsk-server -p rsk-helper; fi; uname -m"#;
    let result = ssh.exec(&["sh", "-c", script, "sh", &stage.path], false)?;
    if result.exit_code != 0 {
        return Ok(result);
    }
    let arch = result.stdout.lines().last().unwrap_or("").trim();
    supported_arch(arch)?;
    let output = out.join(arch);
    fs::create_dir_all(&output)?;
    // Keep verified files until all downloads complete, then promote them together.
    let mut files = vec!["rsk-server", "rsk-helper"];
    for name in &files {
        let path = format!("{}/target/release/{name}", stage.path);
        let expected = ssh
            .exec(&["sha256sum", &path], false)?
            .ensure("binary checksum")?;
        ssh.download(&path, &tmp.0.join(name))?;
        let hash = sha256_file(&tmp.0.join(name))?;
        if expected.stdout.split_whitespace().next() != Some(hash.as_str()) {
            bail!("Downloaded binary hash mismatch");
        }
    }
    let lock = format!("{}/Cargo.lock", stage.path);
    let lock_sum = ssh
        .exec(&["sha256sum", &lock], false)?
        .ensure("lockfile checksum")?;
    ssh.download(&lock, &tmp.0.join("Cargo.lock"))?;
    let lock_hash = sha256_file(&tmp.0.join("Cargo.lock"))?;
    if lock_sum.stdout.split_whitespace().next() != Some(lock_hash.as_str()) {
        bail!("Cargo.lock hash mismatch");
    }
    files.push("Cargo.lock");
    for name in files {
        fs::copy(tmp.0.join(name), output.join(name))?;
    }
    let manifest = serde_json::json!({"version":rsk_core::VERSION,"arch":arch,"sha256":{"rsk-server":sha256_file(&output.join("rsk-server"))?,"rsk-helper":sha256_file(&output.join("rsk-helper"))?,"Cargo.lock":sha256_file(&output.join("Cargo.lock"))?}});
    fs::write(
        output.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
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
fn stage_release(project: &Path, ssh: &Ssh) -> Result<(Scratch, String)> {
    let arch = ssh
        .exec(&["uname", "-m"], false)?
        .ensure("target arch")?
        .stdout
        .trim()
        .to_string();
    supported_arch(&arch)?;
    let binaries = project.join("bin/linux").join(&arch);
    let manifest: serde_json::Value = serde_json::from_slice(
        &fs::read(binaries.join("manifest.json")).context("Build Linux artifacts first")?,
    )?;
    if manifest["version"].as_str() != Some(rsk_core::VERSION)
        || manifest["arch"].as_str() != Some(arch.as_str())
    {
        bail!("Artifact version/architecture mismatch");
    }
    let tmp = Scratch::new()?;
    let root = tmp.0.join("release");
    fs::create_dir_all(root.join("bin"))?;
    fs::create_dir(root.join("scripts"))?;
    for name in ["rsk-server", "rsk-helper"] {
        let h = sha256_file(&binaries.join(name))?;
        if manifest["sha256"][name].as_str() != Some(h.as_str()) {
            bail!("Artifact hash mismatch: {name}");
        }
        fs::copy(binaries.join(name), root.join("bin").join(name))?;
    }
    fs::copy(project.join("VERSION"), root.join("VERSION"))?;
    for script in ["install.sh", "manage.sh"] {
        fs::copy(
            project.join("scripts").join(script),
            root.join("scripts").join(script),
        )?;
    }
    let archive = tmp.0.join("release.tar.gz");
    pack(&root, &archive, &["VERSION", "bin", "scripts"])?;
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
