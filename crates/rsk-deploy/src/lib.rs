//! Common deployment core for CLI and local Axum.
mod archive;
mod linux_build;
mod manifest;
mod release;
use anyhow::{bail, Result};
use archive::send_verified;
pub use linux_build::build_linux;
pub use manifest::verify_local_release;
use release::stage_release;
use rsk_core::{Operation, Outcome, SudoAuth, Target};
use rsk_ssh::Ssh;
use std::path::Path;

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
            let script=format!("{}/scripts/install.sh",stage.path());
            // install.sh restores the previous release on TERM, so it may be timed out remotely.
            let mut out=ssh.exec_sudo(&["bash",&script,stage.path()],&auth,true)?;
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
