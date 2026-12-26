//! Common deployment core for CLI and local Axum.
mod archive;
mod linux_build;
mod manifest;
mod release;
mod welcome;
use anyhow::{bail, Result};
use archive::send_verified;
use linux_build::build_on;
pub use manifest::verify_local_release;
use release::stage_release;
use rsk_core::{Mode, Operation, Outcome, SudoAuth, Target};
use rsk_ssh::{staging, Remote, Ssh};
use std::path::Path;
pub use welcome::{
    is_first_install, password_look_up, web_access, welcome, InitialPassword, WebAccess,
};

/// What `check` reports; it fails when a command is missing that a deployment needs.
const CHECK: &str = "set -e; cat /etc/os-release; uname -m; uname -r; df -h /; if command -v ss >/dev/null; then ss -lntu; fi; command -v apt-get; command -v systemctl";

pub fn run_operation(
    target: Target,
    op: Operation,
    project: &Path,
    confirm: bool,
    auth: SudoAuth,
    mode: Option<Mode>,
) -> Result<Outcome> {
    let host = target.host.clone();
    run_with(|| Ssh::new(target), op, project, confirm, auth, mode, &host)
}

/// The checks come first: `connect` is what reaches the SSH client and the user's state.
fn run_with<R: Remote>(
    connect: impl FnOnce() -> Result<R>,
    op: Operation,
    project: &Path,
    confirm: bool,
    auth: SudoAuth,
    mode: Option<Mode>,
    host: &str,
) -> Result<Outcome> {
    if op.needs_confirmation() && !confirm {
        bail!("Explicit confirmation required: {}", op.action());
    }
    auth.check(op)?;
    if op == Operation::BuildLinux {
        return build_on(connect, project, &project.join("bin/linux"));
    }
    operate(&connect()?, op, project, &auth, mode, host)
}

/// The remote part of an operation; `run_operation` has checked confirmation and authentication.
fn operate(
    ssh: &dyn Remote,
    op: Operation,
    project: &Path,
    auth: &SudoAuth,
    mode: Option<Mode>,
    host: &str,
) -> Result<Outcome> {
    match op {
        Operation::Check => ssh.exec(&["sh", "-c", CHECK], false),
        Operation::Deploy | Operation::Update => {
            let (_tmp, archive) = stage_release(project, ssh)?;
            let stage = staging(ssh)?;
            send_verified(&stage, Path::new(&archive))?;
            let script = format!("{}/scripts/install.sh", stage.path());
            // An empty mode leaves the server's as it is; the host is one more name for the
            // web certificate.
            let mode = mode.map_or("", Mode::as_str);
            let install = ["bash", &script, stage.path(), mode, host];
            // install.sh restores the previous release on TERM, so it may be timed out remotely.
            let run = ssh.exec_sudo(&install, auth, true);
            // Neither a lost connection nor an expired deadline stops the installer, which is
            // still reading these files.
            let lost = match &run {
                Ok(out) => out.exit_code == 255,
                Err(error) => format!("{error:#}").contains("remote state unknown"),
            };
            let left = format!("{} was left on the server", stage.path());
            if lost {
                stage.keep();
            }
            let mut out = match run {
                // One message: the local WebUI shows only the outermost one.
                Err(error) if lost => bail!("{error:#}; {left}"),
                run => run?,
            };
            if lost {
                out.stderr
                    .push_str(&format!("\n{left}; the installer may still be running."));
            }
            if matches!(auth, SudoAuth::Interactive) {
                out.stdout = "Interactive deployment finished".into();
            }
            Ok(out)
        }
        _ => {
            let args = [
                "bash",
                "/opt/radiusserverkit/current/scripts/manage.sh",
                op.action(),
            ];
            if op.privileged() {
                ssh.exec_sudo(&args, auth, false)
            } else {
                ssh.exec(&args, false)
            }
        }
    }
}

#[cfg(test)]
mod auth_tests {
    use super::*;
    use rsk_core::SudoPassword;
    use rsk_ssh::testing::FakeRemote;

    fn attempt(op: Operation, confirm: bool) -> String {
        let auth = SudoAuth::Password(SudoPassword::new(b"synthetic".to_vec()).unwrap());
        // A guard that is gone would reach this, not the real SSH client or user state.
        let never = || -> Result<FakeRemote> { panic!("connected") };
        run_with(never, op, Path::new("."), confirm, auth, None, "192.0.2.1")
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
mod dispatch_tests {
    use super::*;
    use crate::manifest::tests::fixture;
    use rsk_core::testing::TempDir;
    use rsk_ssh::testing::{FakeRemote, STAGE};

    fn run(remote: &FakeRemote, op: Operation, project: &Path) -> Result<Outcome> {
        operate(
            remote,
            op,
            project,
            &SudoAuth::NonInteractive,
            None,
            "192.0.2.1",
        )
    }
    fn project() -> TempDir {
        let dir = TempDir::new().unwrap();
        fixture(dir.path()).unwrap();
        dir
    }
    #[test]
    fn privileged_operations_go_through_sudo() {
        let script = "bash /opt/radiusserverkit/current/scripts/manage.sh";
        for op in [
            Operation::Repair,
            Operation::Rollback,
            Operation::Uninstall,
            // The reports are readable by root and the web service only.
            Operation::Report,
        ] {
            let remote = FakeRemote::new();
            run(&remote, op, Path::new(".")).unwrap();
            assert_eq!(remote.calls(), [format!("sudo {script} {}", op.action())]);
        }
        for op in [Operation::Status] {
            let remote = FakeRemote::new();
            run(&remote, op, Path::new(".")).unwrap();
            assert_eq!(remote.calls(), [format!("{script} {}", op.action())]);
        }
    }
    #[test]
    fn a_deployment_installs_from_the_verified_stage_and_removes_it() {
        let dir = project();
        for op in [Operation::Deploy, Operation::Update] {
            let remote = FakeRemote::new();
            run(&remote, op, dir.path()).unwrap();
            let calls = remote.calls();
            let install =
                format!("sudo timeout bash {STAGE}/scripts/install.sh {STAGE}  192.0.2.1");
            let extracted = calls
                .iter()
                .position(|c| c.starts_with("tar -xzf"))
                .unwrap();
            let installed = calls.iter().position(|c| *c == install).unwrap();
            assert!(extracted < installed, "{calls:?}");
            assert_eq!(calls.last().unwrap(), &format!("rm -rf -- {STAGE}"));
        }
    }
    #[test]
    fn the_installer_is_given_the_mode_and_the_host() {
        let dir = project();
        // With no mode the argument is empty, so that the host stays the third one.
        for (mode, word) in [
            (None, ""),
            (Some(Mode::General), "general"),
            (Some(Mode::Developer), "developer"),
        ] {
            let remote = FakeRemote::new();
            let auth = SudoAuth::NonInteractive;
            let op = Operation::Deploy;
            operate(&remote, op, dir.path(), &auth, mode, "radius.lab").unwrap();
            let install =
                format!("sudo timeout bash {STAGE}/scripts/install.sh {STAGE} {word} radius.lab");
            assert!(remote.calls().contains(&install), "{:?}", remote.calls());
        }
    }
    #[test]
    fn the_mode_and_the_host_reach_the_installer_from_the_entry_point() {
        let dir = project();
        let remote = FakeRemote::new();
        run_with(
            || Ok(&remote),
            Operation::Deploy,
            dir.path(),
            true,
            SudoAuth::NonInteractive,
            Some(Mode::General),
            "radius.lab",
        )
        .unwrap();
        let install =
            format!("sudo timeout bash {STAGE}/scripts/install.sh {STAGE} general radius.lab");
        assert!(remote.calls().contains(&install), "{:?}", remote.calls());
    }
    #[test]
    fn nothing_is_installed_when_a_step_before_it_fails() {
        let dir = project();
        let zeros = "0".repeat(64);
        for (command, code, output) in [("sha256sum", 0, zeros.as_str()), ("tar -xzf", 2, "")] {
            let remote = FakeRemote::new();
            remote.reply(command, code, output);
            assert!(run(&remote, Operation::Deploy, dir.path()).is_err());
            assert!(!remote.called("sudo"), "{command}");
            assert!(remote.called("rm -rf"), "{command}: the stage is removed");
        }
    }
    #[test]
    fn an_unsupported_target_receives_nothing() {
        let dir = project();
        let remote = FakeRemote::new();
        remote.reply("uname", 0, "aarch64");
        assert!(run(&remote, Operation::Deploy, dir.path()).is_err());
        assert_eq!(remote.calls(), ["uname -m"]);
    }
    #[test]
    fn a_stage_the_installer_may_still_be_reading_is_left_on_the_server() {
        let dir = project();
        let install = format!("bash {STAGE}/scripts/install.sh");
        let expired = FakeRemote::new();
        expired.fail(&install, "Operation timed out; remote state unknown");
        let error = run(&expired, Operation::Deploy, dir.path()).unwrap_err();
        assert!(
            format!("{error:#}").contains(&format!("{STAGE} was left")),
            "{error:#}"
        );
        assert!(!expired.called("rm -rf"));
        // The local WebUI shows only the outermost message: it must say why, too.
        assert!(error.to_string().contains("timed out"), "{error}");
        let dropped = FakeRemote::new();
        dropped.reply(&install, 255, "");
        let out = run(&dropped, Operation::Deploy, dir.path()).unwrap();
        assert!(
            out.stderr.contains(&format!("{STAGE} was left")),
            "{}",
            out.stderr
        );
        assert!(!dropped.called("rm -rf"));
    }
    #[test]
    fn a_refused_or_failed_installation_still_removes_its_stage() {
        let dir = project();
        let install = format!("bash {STAGE}/scripts/install.sh");
        let refused = FakeRemote::new();
        refused.fail(&install, "sudo authentication failed");
        assert!(run(&refused, Operation::Deploy, dir.path()).is_err());
        assert!(refused.called("rm -rf"));
        let failed = FakeRemote::new();
        failed.reply(&install, 2, "");
        run(&failed, Operation::Deploy, dir.path()).unwrap();
        assert!(failed.called("rm -rf"));
    }
    #[cfg(unix)]
    #[test]
    fn a_server_without_apt_or_systemd_fails_the_check() {
        let bin = TempDir::new().unwrap();
        let stub = |name: &str| {
            let path = bin.path().join(name);
            std::fs::write(&path, "#!/bin/sh\n").unwrap();
            rsk_core::set_mode(&path, 0o755).unwrap();
        };
        let check = || {
            std::process::Command::new("/bin/sh")
                .args(["-c", CHECK])
                .env("PATH", bin.path())
                .output()
                .unwrap()
                .status
                .success()
        };
        for name in ["cat", "uname", "df", "ss", "systemctl"] {
            stub(name);
        }
        assert!(!check(), "no apt-get");
        stub("apt-get");
        assert!(check());
        std::fs::remove_file(bin.path().join("systemctl")).unwrap();
        assert!(!check(), "no systemctl");
        stub("systemctl");
        // ss comes with iproute2, which the deployment installs.
        std::fs::remove_file(bin.path().join("ss")).unwrap();
        assert!(check(), "a host without ss can still be deployed to");
    }
}
