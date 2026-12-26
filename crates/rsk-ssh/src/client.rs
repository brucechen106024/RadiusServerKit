//! One enrolled target: pinned SSH options and remote command execution.
use crate::{hostkey::pinned, openssh::openssh, sudo::sudo_line, sudo_failure};
use anyhow::{bail, Result};
use rsk_core::{
    capture_deadline, remote_command, set_mode, state_dir, status_deadline, Outcome, SudoAuth,
    Target,
};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};

/// How long to wait for a privileged remote command before giving up on it.
const LOCAL_LIMIT: Duration = Duration::from_secs(1900);

/// How long each kind of remote work may take before it is given up on.
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub(crate) command: Duration,
    pub(crate) transfer: Duration,
    /// Privileged commands and the remote build.
    pub(crate) slow: Duration,
    /// Local tools that run before a connection, such as the pin check.
    pub(crate) local: Duration,
}
pub(crate) const LIMITS: Limits = Limits {
    command: Duration::from_secs(300),
    transfer: Duration::from_secs(600),
    slow: LOCAL_LIMIT,
    local: Duration::from_secs(60),
};

pub struct Ssh {
    pub target: Target,
    pub(crate) dir: PathBuf,
    pub(crate) limits: Limits,
}
impl Ssh {
    pub fn new(target: Target) -> Result<Self> {
        target.validate()?;
        let dir = state_dir()?.join("ssh").join(target.id());
        fs::create_dir_all(&dir)?;
        set_mode(&dir, 0o700)?;
        Ok(Self {
            target,
            dir,
            limits: LIMITS,
        })
    }
    pub(crate) fn key(&self) -> PathBuf {
        self.dir.join("id_ed25519")
    }
    pub(crate) fn known(&self) -> PathBuf {
        self.dir.join("known_hosts")
    }
    pub(crate) fn config(&self) -> PathBuf {
        self.dir.join("empty_config")
    }
    pub(crate) fn host(&self) -> String {
        format!("{}@{}", self.target.username, self.target.host)
    }
    pub(crate) fn scp_host(&self) -> String {
        if self.target.host.contains(':') {
            format!("{}@[{}]", self.target.username, self.target.host)
        } else {
            self.host()
        }
    }
    pub(crate) fn options(&self, cmd: &mut Command, copy: bool, batch: bool) -> Result<()> {
        if !self.known().is_file() || !self.key().is_file() {
            bail!("Target not enrolled")
        }
        if !pinned(&self.known(), &self.target.fingerprint, self.limits.local)? {
            bail!("Pinned host key file changed");
        }
        let config = self.config();
        if !config.exists() {
            fs::write(&config, b"")?;
        }
        let known = self.known().to_string_lossy().replace('\\', "/");
        if known.contains('"') {
            bail!("Unsupported state path");
        }
        // Strictly pin this profile, ignore personal/global ssh_config and other known hosts.
        cmd.arg("-F")
            .arg(config)
            .arg(if copy { "-P" } else { "-p" })
            .arg(self.target.port.to_string())
            .arg("-i")
            .arg(self.key())
            .arg("-o")
            .arg("IdentitiesOnly=yes")
            .arg("-o")
            .arg("StrictHostKeyChecking=yes")
            .arg("-o")
            .arg(format!("UserKnownHostsFile=\"{known}\""))
            .arg("-o")
            .arg(format!("GlobalKnownHostsFile=\"{known}\""))
            .arg("-o")
            .arg("UpdateHostKeys=no")
            .arg("-o")
            .arg("ConnectTimeout=15")
            .arg("-o")
            .arg("ServerAliveInterval=15")
            .arg("-o")
            .arg("ServerAliveCountMax=3")
            .arg("-o")
            .arg(if batch {
                "BatchMode=yes"
            } else {
                "BatchMode=no"
            });
        if batch {
            cmd.arg("-o").arg("PreferredAuthentications=publickey");
        }
        Ok(())
    }
    pub fn exec(&self, args: &[&str], sudo: bool) -> Result<Outcome> {
        capture_deadline(&mut self.command(args, sudo)?, b"", self.limits.command)
    }
    /// Like `exec`, for work that takes many minutes.
    pub fn exec_slow(&self, args: &[&str]) -> Result<Outcome> {
        capture_deadline(&mut self.command(args, false)?, b"", self.limits.slow)
    }
    /// The command `exec` runs.
    pub(crate) fn command(&self, args: &[&str], sudo: bool) -> Result<Command> {
        let mut cmd = openssh("ssh")?;
        self.options(&mut cmd, false, true)?;
        let mut all = Vec::new();
        if sudo {
            all.extend(["sudo", "-n", "--"]);
        }
        all.extend_from_slice(args);
        cmd.arg("-T").arg(self.host()).arg(remote_command(&all));
        Ok(cmd)
    }
    /// Runs a privileged command. `remote_timeout` is only for scripts that restore themselves.
    pub fn exec_sudo(
        &self,
        args: &[&str],
        auth: &SudoAuth,
        remote_timeout: bool,
    ) -> Result<Outcome> {
        let remote = sudo_line(args, auth, remote_timeout);
        let password = match auth {
            SudoAuth::Interactive => {
                self.exec_terminal(remote)?;
                return Ok(Outcome {
                    exit_code: 0,
                    stdout: "Interactive operation finished".into(),
                    stderr: String::new(),
                });
            }
            SudoAuth::Password(password) => Some(password),
            SudoAuth::NonInteractive => None,
        };
        let mut cmd = openssh("ssh")?;
        self.options(&mut cmd, false, true)?;
        cmd.arg("-T").arg(self.host()).arg(remote);
        let line = password.map(|p| p.line());
        let mut out = capture_deadline(
            &mut cmd,
            line.as_ref().map_or(&[][..], |l| l.as_slice()),
            self.limits.slow,
        )?;
        if let Some(password) = password {
            out.stdout = password.redact(&out.stdout);
            out.stderr = password.redact(&out.stderr);
        }
        if out.exit_code != 0 {
            if let Some(message) = sudo_failure(&out.stderr) {
                bail!("{message}");
            }
        }
        Ok(out)
    }
    /// sudo asks for the password in the caller's terminal, so output is not captured.
    fn exec_terminal(&self, remote: String) -> Result<()> {
        let mut cmd = openssh("ssh")?;
        self.options(&mut cmd, false, true)?;
        cmd.arg("-t")
            .arg(self.host())
            .arg(remote)
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit());
        let status = status_deadline(&mut cmd, self.limits.slow)?;
        // ssh reserves 255 for itself: the command may still be running.
        if status.code() == Some(255) {
            bail!("Connection lost; remote state unknown");
        }
        if !status.success() {
            bail!("Remote operation failed: {status}");
        }
        Ok(())
    }
    pub fn tunnel(&self, local: u16) -> Result<()> {
        if local == 0 {
            bail!("Invalid port")
        }
        let mut cmd = openssh("ssh")?;
        self.options(&mut cmd, false, true)?;
        let status = cmd
            .args([
                "-N",
                "-o",
                "ExitOnForwardFailure=yes",
                "-L",
                &format!("127.0.0.1:{local}:127.0.0.1:443"),
            ])
            .arg(self.host())
            .status()?;
        if !status.success() {
            bail!("Tunnel failed")
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rsk_core::testing::{target, TempDir};

    /// A profile whose state lives in `dir`, for tests of every module.
    pub(crate) fn ssh(dir: &TempDir, host: &str) -> Ssh {
        Ssh {
            target: Target {
                host: host.into(),
                ..target()
            },
            dir: dir.path().to_path_buf(),
            limits: LIMITS,
        }
    }
    /// A profile pointing at a local server that accepts connections and then says nothing.
    fn silent() -> (TempDir, Ssh) {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let held: Vec<_> = server.incoming().collect();
            drop(held);
        });
        let dir = TempDir::new().unwrap();
        let mut ssh = ssh(&dir, "127.0.0.1");
        ssh.target.port = port;
        let (line, fingerprint) = crate::hostkey::tests::key(dir.path(), "id_ed25519");
        fs::write(ssh.known(), &line).unwrap();
        ssh.target.fingerprint = fingerprint;
        (dir, ssh)
    }
    fn gives_up<T: std::fmt::Debug>(work: impl FnOnce() -> Result<T>) -> Duration {
        let start = std::time::Instant::now();
        let error = work().expect_err("nothing answered").to_string();
        assert!(error.contains("timed out"), "{error}");
        start.elapsed()
    }
    #[test]
    fn a_remote_command_that_hangs_is_given_up_on() {
        let (_dir, mut ssh) = silent();
        ssh.limits.command = Duration::from_millis(500);
        assert!(gives_up(|| ssh.exec(&["id"], false)) < Duration::from_secs(8));
    }
    #[test]
    fn a_hung_pin_check_is_given_up_on() {
        let (_dir, mut ssh) = silent();
        // No tool can finish in no time.
        ssh.limits.local = Duration::ZERO;
        gives_up(|| ssh.exec(&["id"], false));
    }
    #[test]
    fn enrollment_gives_up_on_a_server_that_says_nothing() {
        let (_dir, mut ssh) = silent();
        // Without a pin, enrollment scans first: nothing is logged in to or saved.
        fs::remove_file(ssh.known()).unwrap();
        ssh.limits.command = Duration::from_millis(300);
        assert!(gives_up(|| ssh.enroll(false)) < Duration::from_secs(4));
    }
    #[test]
    fn a_transfer_that_hangs_is_given_up_on() {
        let (dir, mut ssh) = silent();
        ssh.limits.transfer = Duration::from_millis(500);
        let file = dir.path().join("file");
        fs::write(&file, "x").unwrap();
        let remote = "/tmp/rsk-stage.abcd1234/file";
        assert!(gives_up(|| ssh.upload(&file, remote)) < Duration::from_secs(8));
        assert!(gives_up(|| ssh.download(remote, &file)) < Duration::from_secs(8));
    }
    #[test]
    fn a_sudo_run_in_the_terminal_that_hangs_is_given_up_on() {
        let (_dir, mut ssh) = silent();
        ssh.limits.slow = Duration::from_millis(500);
        let run = || ssh.exec_sudo(&["true"], &SudoAuth::Interactive, false);
        assert!(gives_up(run) < Duration::from_secs(8));
    }
    #[test]
    fn a_long_build_is_not_cut_off_by_the_command_limit() {
        let (_dir, mut ssh) = silent();
        ssh.limits.command = Duration::from_millis(100);
        ssh.limits.slow = Duration::from_secs(3);
        let remote: &dyn crate::Remote = &ssh;
        let waited = gives_up(|| remote.exec_slow(&["true"]));
        assert!(
            waited >= Duration::from_secs(3) && waited < Duration::from_secs(10),
            "{waited:?}"
        );
    }
    fn arguments(ssh: &Ssh, copy: bool, batch: bool) -> Vec<String> {
        let mut cmd = Command::new("ssh");
        ssh.options(&mut cmd, copy, batch).unwrap();
        cmd.get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }
    #[test]
    fn sftp_brackets_an_ipv6_host() {
        let dir = TempDir::new().unwrap();
        assert_eq!(ssh(&dir, "2001:db8::1").scp_host(), "nobody@[2001:db8::1]");
        assert_eq!(ssh(&dir, "192.0.2.1").scp_host(), "nobody@192.0.2.1");
    }
    #[test]
    fn nothing_runs_without_an_enrolled_key_and_a_matching_pin() {
        let dir = TempDir::new().unwrap();
        let mut ssh = ssh(&dir, "192.0.2.1");
        assert!(ssh
            .exec(&["id"], false)
            .unwrap_err()
            .to_string()
            .contains("not enrolled"));
        assert!(ssh.tunnel(0).is_err());
        let (line, fingerprint) = crate::hostkey::tests::key(dir.path(), "id_ed25519");
        fs::write(ssh.known(), &line).unwrap();
        assert!(ssh
            .exec(&["id"], false)
            .unwrap_err()
            .to_string()
            .contains("changed"));
        ssh.target.fingerprint = fingerprint;
        let strict = arguments(&ssh, false, true);
        for expected in [
            "StrictHostKeyChecking=yes",
            "IdentitiesOnly=yes",
            "BatchMode=yes",
            "-p",
        ] {
            assert!(
                strict.iter().any(|a| a == expected),
                "{expected}: {strict:?}"
            );
        }
        let first_login = arguments(&ssh, true, false);
        assert!(first_login.iter().any(|a| a == "-P"));
        assert!(!first_login
            .iter()
            .any(|a| a == "PreferredAuthentications=publickey"));
    }
    #[test]
    fn only_this_profiles_configuration_and_pins_are_used() {
        let dir = TempDir::new().unwrap();
        let mut ssh = ssh(&dir, "192.0.2.1");
        let (line, fingerprint) = crate::hostkey::tests::key(dir.path(), "id_ed25519");
        fs::write(ssh.known(), &line).unwrap();
        ssh.target.fingerprint = fingerprint;
        let known = ssh.known().to_string_lossy().replace('\\', "/");
        // Command, first login and file copy alike.
        for (copy, batch) in [(false, true), (false, false), (true, true), (true, false)] {
            let args = arguments(&ssh, copy, batch);
            for expected in [
                format!("UserKnownHostsFile=\"{known}\""),
                format!("GlobalKnownHostsFile=\"{known}\""),
                "UpdateHostKeys=no".into(),
                "StrictHostKeyChecking=yes".into(),
                "IdentitiesOnly=yes".into(),
            ] {
                let at = args.iter().position(|a| *a == expected);
                assert!(
                    at.is_some_and(|at| args[at - 1] == "-o"),
                    "{expected}: {args:?}"
                );
            }
            // Personal and system ssh_config are replaced by an empty file.
            let config = args.iter().position(|a| a == "-F").expect("-F") + 1;
            assert_eq!(fs::read(&args[config]).unwrap(), b"");
        }
        assert!(arguments(&ssh, false, true)
            .iter()
            .any(|a| a == "PreferredAuthentications=publickey"));
    }
    #[test]
    fn a_terminal_run_that_loses_the_connection_says_the_remote_state_is_unknown() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        std::thread::spawn(move || server.incoming().for_each(drop));
        let (_dir, mut ssh) = silent();
        ssh.target.port = port;
        let error = ssh
            .exec_sudo(&["true"], &SudoAuth::Interactive, false)
            .unwrap_err()
            .to_string();
        assert!(error.contains("remote state unknown"), "{error}");
    }
}
