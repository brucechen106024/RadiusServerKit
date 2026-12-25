//! One enrolled target: pinned SSH options and remote command execution.
use crate::{hostkey::pinned, openssh::openssh, sudo_command, sudo_failure};
use anyhow::{bail, Result};
use rsk_core::{
    capture, capture_deadline, remote_command, set_mode, state_dir, Outcome, SudoAuth, Target,
};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};

/// How long to wait for a privileged remote command before giving up on it.
const LOCAL_LIMIT: Duration = Duration::from_secs(1900);

pub struct Ssh {
    pub target: Target,
    pub(crate) dir: PathBuf,
}
impl Ssh {
    pub fn new(target: Target) -> Result<Self> {
        target.validate()?;
        let dir = state_dir()?.join("ssh").join(target.id());
        fs::create_dir_all(&dir)?;
        set_mode(&dir, 0o700)?;
        Ok(Self { target, dir })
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
        if !pinned(&self.known(), &self.target.fingerprint)? {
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
        let mut cmd = openssh("ssh")?;
        self.options(&mut cmd, false, true)?;
        let mut all = Vec::new();
        if sudo {
            all.extend(["sudo", "-n", "--"]);
        }
        all.extend_from_slice(args);
        capture(cmd.arg("-T").arg(self.host()).arg(remote_command(&all)))
    }
    /// Runs a privileged command. `remote_timeout` is only for scripts that restore themselves.
    pub fn exec_sudo(
        &self,
        args: &[&str],
        auth: &SudoAuth,
        remote_timeout: bool,
    ) -> Result<Outcome> {
        let password = match auth {
            SudoAuth::Interactive => {
                self.exec_interactive(args, true)?;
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
        cmd.arg("-T")
            .arg(self.host())
            .arg(sudo_command(args, password.is_some(), remote_timeout));
        let line = password.map(|p| p.line());
        let mut out = capture_deadline(
            &mut cmd,
            line.as_ref().map_or(&[][..], |l| l.as_slice()),
            LOCAL_LIMIT,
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
    pub fn exec_interactive(&self, args: &[&str], sudo: bool) -> Result<()> {
        let mut cmd = openssh("ssh")?;
        self.options(&mut cmd, false, true)?;
        let mut all = Vec::new();
        if sudo {
            all.extend(["sudo", "--"]);
        }
        all.extend_from_slice(args);
        let status = cmd
            .arg("-t")
            .arg(self.host())
            .arg(remote_command(&all))
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .status()?;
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
