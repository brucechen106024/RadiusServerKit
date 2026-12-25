//! OpenSSH adapter. SSH implementation is delegated to the OS tool, not reimplemented.
use anyhow::{anyhow, bail, Result};
use rsk_core::{
    capture, capture_deadline, capture_input, remote_command, state_dir, Outcome, SudoAuth, Target,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

/// How long to wait for a privileged remote command before giving up on it.
const LOCAL_LIMIT: Duration = Duration::from_secs(1900);

/// The remote command line for a privileged operation. The password is never part of it.
pub fn sudo_command(args: &[&str], password: bool, remote_timeout: bool) -> String {
    let mut all = vec!["env", "LC_ALL=C", "sudo"];
    if password {
        // -k: a cached authorization must not make a wrong password look right.
        all.extend(["-S", "-k", "-p", ""]);
    } else {
        all.push("-n");
    }
    all.push("--");
    if remote_timeout {
        all.extend(["timeout", "--kill-after=60", "1800"]);
    }
    if password {
        // If sudo did not need the password, the script must still not be able to read it.
        all.extend(["sh", "-c", "exec </dev/null; exec \"$@\"", "sh"]);
    }
    all.extend_from_slice(args);
    remote_command(&all)
}
/// A fixed message when sudo itself refused; its own output is not passed on.
pub fn sudo_failure(stderr: &str) -> Option<&'static str> {
    if stderr.contains("sudo: a password is required") {
        Some("sudo needs a password: use --interactive or --sudo-password-stdin, or fill in the password field")
    } else if stderr.contains("incorrect password attempt")
        || stderr.contains("no password was provided")
    {
        Some("sudo authentication failed")
    } else {
        None
    }
}

/// On Windows always use the built-in OpenSSH client. A PATH lookup can pick another build (for
/// example the one shipped with Git), which parses the quoted options differently.
fn openssh(name: &str) -> Result<Command> {
    #[cfg(windows)]
    return Ok(Command::new(system_openssh(
        std::env::var_os("SystemRoot"),
        name,
    )?));
    #[cfg(not(windows))]
    Ok(Command::new(name))
}
#[cfg(windows)]
fn system_openssh(root: Option<std::ffi::OsString>, name: &str) -> Result<PathBuf> {
    root.map(|root| {
        PathBuf::from(root)
            .join("System32")
            .join("OpenSSH")
            .join(format!("{name}.exe"))
    })
    .filter(|path| path.is_file())
    .ok_or_else(|| {
        anyhow!("Windows {name}.exe not found in System32\\OpenSSH. Install the OpenSSH Client optional feature.")
    })
}
/// True only when the file holds at least one key and every key has the expected fingerprint.
fn pinned(known_hosts: &Path, fingerprint: &str) -> Result<bool> {
    let listed = capture(
        openssh("ssh-keygen")?
            .args(["-E", "sha256", "-lf"])
            .arg(known_hosts),
    )?
    .ensure("check host pin")?;
    let mut pins = listed
        .stdout
        .lines()
        .filter_map(|l| l.split_whitespace().nth(1))
        .peekable();
    Ok(pins.peek().is_some() && pins.all(|p| p == fingerprint))
}
/// Keep only the offered keys that match the out-of-band fingerprint, as known_hosts lines.
fn matching_keys(candidates: &str, target: &Target) -> Result<String> {
    let host = if target.port == 22 {
        target.host.clone()
    } else {
        format!("[{}]:{}", target.host, target.port)
    };
    let mut matched = String::new();
    for line in candidates
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
    {
        let parts: Vec<_> = line.split_whitespace().collect();
        if parts.len() != 3 {
            continue;
        }
        // ssh-keygen reads the candidate from stdin. The host field is reconstructed here.
        let fp = capture_input(
            openssh("ssh-keygen")?.args(["-E", "sha256", "-lf", "-"]),
            format!("{line}\n").as_bytes(),
        )?;
        if fp.exit_code == 0
            && fp
                .stdout
                .split_whitespace()
                .any(|v| v == target.fingerprint)
        {
            matched.push_str(&format!("{host} {} {}\n", parts[1], parts[2]));
        }
    }
    if matched.is_empty() {
        bail!(
            "Host key not matched. Verify the SHA256 fingerprint directly on the Ubuntu console."
        );
    }
    Ok(matched)
}
pub struct Ssh {
    pub target: Target,
    dir: PathBuf,
}
impl Ssh {
    pub fn new(target: Target) -> Result<Self> {
        target.validate()?;
        let dir = state_dir()?.join("ssh").join(target.id());
        fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        }
        Ok(Self { target, dir })
    }
    fn key(&self) -> PathBuf {
        self.dir.join("id_ed25519")
    }
    fn known(&self) -> PathBuf {
        self.dir.join("known_hosts")
    }
    fn config(&self) -> PathBuf {
        self.dir.join("empty_config")
    }
    fn host(&self) -> String {
        format!("{}@{}", self.target.username, self.target.host)
    }
    fn scp_host(&self) -> String {
        if self.target.host.contains(':') {
            format!("{}@[{}]", self.target.username, self.target.host)
        } else {
            self.host()
        }
    }
    fn options(&self, cmd: &mut Command, copy: bool, batch: bool) -> Result<()> {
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
    /// Read the offered host key with ssh itself, without authenticating. The result is only a
    /// candidate: enroll() keeps it solely when it matches the out-of-band fingerprint.
    fn probe_host_key(&self) -> Result<String> {
        let probe = self.dir.join("probe_known_hosts");
        let _ = fs::remove_file(&probe);
        let config = self.config();
        fs::write(&config, b"")?;
        let file = probe.to_string_lossy().replace('\\', "/");
        if file.contains('"') {
            bail!("Unsupported state path");
        }
        let mut cmd = openssh("ssh")?;
        cmd.arg("-F")
            .arg(config)
            .arg("-p")
            .arg(self.target.port.to_string());
        for option in [
            "StrictHostKeyChecking=accept-new",
            "HostKeyAlgorithms=ssh-ed25519",
            "PreferredAuthentications=none",
            "BatchMode=yes",
            "HashKnownHosts=no",
            "UpdateHostKeys=no",
            "ForwardAgent=no",
            "ConnectTimeout=5",
        ] {
            cmd.arg("-o").arg(option);
        }
        cmd.arg("-o")
            .arg(format!("UserKnownHostsFile=\"{file}\""))
            .arg("-o")
            .arg(format!("GlobalKnownHostsFile=\"{file}\""));
        // Authentication is expected to fail; only the recorded host key matters.
        let ran = capture(cmd.arg("-T").arg(self.host()).arg("exit"));
        let keys = fs::read_to_string(&probe).unwrap_or_default();
        let _ = fs::remove_file(&probe);
        let ran = ran?;
        if keys.trim().is_empty() {
            bail!(
                "Could not read the SSH host key; check the address, port and sshd: {}",
                ran.stderr.trim()
            );
        }
        Ok(keys)
    }
    /// Match an out-of-band fingerprint. ssh-keyscan is never accepted merely because it returned a key.
    pub fn enroll(&self, build: bool) -> Result<()> {
        if self.known().exists() {
            if !pinned(&self.known(), &self.target.fingerprint)? {
                bail!("Existing pin differs; review and remove old profile manually");
            }
        } else {
            let result = capture(
                openssh("ssh-keyscan")?
                    .arg("-T")
                    .arg("5")
                    .arg("-p")
                    .arg(self.target.port.to_string())
                    .arg(&self.target.host),
            )?;
            let mut candidates = result.stdout;
            // Windows OpenSSH 9.5 ssh-keyscan cannot negotiate with newer servers and returns no keys.
            if candidates
                .lines()
                .all(|l| l.starts_with('#') || l.trim().is_empty())
            {
                candidates = self.probe_host_key()?;
            }
            fs::write(self.known(), matching_keys(&candidates, &self.target)?)?;
        }
        if !self.key().exists() {
            capture(
                openssh("ssh-keygen")?
                    .args(["-t", "ed25519", "-N", "", "-C", "RadiusServerKit"])
                    .arg("-f")
                    .arg(self.key()),
            )?
            .ensure("generate key")?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(self.key(), fs::Permissions::from_mode(0o600))?;
            }
            #[cfg(windows)]
            {
                let who = capture(&mut Command::new("whoami"))?
                    .ensure("Windows account")?
                    .stdout
                    .trim()
                    .to_string();
                let out = capture(Command::new("icacls").arg(self.key()).args([
                    "/inheritance:r",
                    "/grant:r",
                    &format!("{who}:F"),
                ]))?;
                if out.exit_code != 0 {
                    fs::remove_file(self.key())?;
                    bail!("Could not protect private key ACL");
                }
            }
        }
        let public = fs::read_to_string(self.key().with_extension("pub"))?;
        let public = public.trim();
        if !public.starts_with("ssh-ed25519 ") || public.contains('\n') || public.contains('\r') {
            bail!("Unexpected public key format");
        }
        let script = r#"umask 077; mkdir -p "$HOME/.ssh"; chmod 700 "$HOME/.ssh"; touch "$HOME/.ssh/authorized_keys"; chmod 600 "$HOME/.ssh/authorized_keys"; grep -Fqx -- "$1" "$HOME/.ssh/authorized_keys" || printf '%s\n' "$1" >> "$HOME/.ssh/authorized_keys""#;
        // First password is entered directly into OpenSSH's console prompt.
        let mut cmd = openssh("ssh")?;
        self.options(&mut cmd, false, false)?;
        let status = cmd
            .arg("-T")
            .arg(self.host())
            .arg(remote_command(&["sh", "-c", script, "sh", public]))
            .status()?;
        if !status.success() {
            bail!("Enrollment login failed");
        }
        self.exec(&["id"], false)?
            .ensure("Key authentication verification")?;
        rsk_core::save_target(&self.target, build)?;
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
    fn transfer(&self, local: &Path, remote: &str, upload: bool) -> Result<()> {
        assert_remote_path(remote)?;
        let path = local
            .to_str()
            .ok_or_else(|| anyhow!("Non-UTF8 local path"))?
            .replace('\\', "/");
        if path.contains('"') || path.contains('\n') || path.contains('\r') {
            bail!("Unsafe SFTP path");
        }
        let line = if upload {
            format!("put \"{path}\" {remote}\n")
        } else {
            format!("get {remote} \"{path}\"\n")
        };
        let mut cmd = openssh("sftp")?;
        self.options(&mut cmd, true, true)?;
        capture_input(cmd.args(["-b", "-"]).arg(self.scp_host()), line.as_bytes())?
            .ensure("SFTP transfer")?;
        Ok(())
    }
    pub fn upload(&self, local: &Path, remote: &str) -> Result<()> {
        self.transfer(local, remote, true)
    }
    pub fn download(&self, remote: &str, local: &Path) -> Result<()> {
        self.transfer(local, remote, false)
    }
    pub fn staging(&self) -> Result<Stage<'_>> {
        let out = self
            .exec(&["mktemp", "-d", "/tmp/rsk-stage.XXXXXXXX"], false)?
            .ensure("create stage")?;
        let path = out.stdout.trim().to_string();
        assert_remote_path(&path)?;
        let suffix = path
            .strip_prefix("/tmp/rsk-stage.")
            .ok_or_else(|| anyhow!("Invalid stage path"))?;
        if suffix.len() != 8 || !suffix.bytes().all(|x| x.is_ascii_alphanumeric()) {
            bail!("Unexpected stage path");
        }
        Ok(Stage { ssh: self, path })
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
pub fn assert_remote_path(p: &str) -> Result<()> {
    if !p.starts_with("/tmp/rsk-stage.")
        || p.contains("..")
        || !p
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
    {
        bail!("Unsafe staging path");
    }
    Ok(())
}
pub struct Stage<'a> {
    pub ssh: &'a Ssh,
    pub path: String,
}
impl Drop for Stage<'_> {
    fn drop(&mut self) {
        let _ = self.ssh.exec(&["rm", "-rf", "--", &self.path], false);
    }
}
#[cfg(test)]
mod pin_tests {
    use super::*;
    /// Throwaway key: (scanned-style line, fingerprint).
    fn key(dir: &Path, name: &str) -> (String, String) {
        let path = dir.join(name);
        capture(
            openssh("ssh-keygen")
                .unwrap()
                .args(["-t", "ed25519", "-N", "", "-C", "test", "-f"])
                .arg(&path),
        )
        .unwrap()
        .ensure("keygen")
        .unwrap();
        let public = fs::read_to_string(path.with_extension("pub")).unwrap();
        let listed = capture(
            openssh("ssh-keygen")
                .unwrap()
                .args(["-E", "sha256", "-lf"])
                .arg(path.with_extension("pub")),
        )
        .unwrap();
        let fields: Vec<_> = public.split_whitespace().collect();
        (
            format!("h {} {}\n", fields[0], fields[1]),
            listed.stdout.split_whitespace().nth(1).unwrap().to_string(),
        )
    }
    #[test]
    fn host_key_pinning() {
        let dir = std::env::temp_dir().join(format!("rsk-pin-{}", rsk_core::random_hex(8)));
        fs::create_dir(&dir).unwrap();
        let (good, good_fp) = key(&dir, "a");
        let (other, other_fp) = key(&dir, "b");
        let target = |fingerprint: &str| Target {
            host: "h".into(),
            username: "u".into(),
            port: 22,
            fingerprint: fingerprint.into(),
        };
        // Expected pin; with several offered keys only the matching one is kept.
        assert_eq!(matching_keys(&good, &target(&good_fp)).unwrap(), good);
        let both = format!("# banner\n{other}{good}");
        assert_eq!(matching_keys(&both, &target(&good_fp)).unwrap(), good);
        // Wrong pin and failed discovery are refused.
        assert!(matching_keys(&good, &target(&other_fp)).is_err());
        assert!(matching_keys("", &target(&good_fp)).is_err());
        assert!(matching_keys("# no keys\n", &target(&good_fp)).is_err());
        // A stored known_hosts that was replaced or extended is refused.
        let known = dir.join("known_hosts");
        fs::write(&known, &good).unwrap();
        assert!(pinned(&known, &good_fp).unwrap());
        fs::write(&known, &other).unwrap();
        assert!(!pinned(&known, &good_fp).unwrap());
        fs::write(&known, format!("{good}{other}")).unwrap();
        assert!(!pinned(&known, &good_fp).unwrap());
        fs::remove_dir_all(&dir).unwrap();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn path_restrictions() {
        assert!(assert_remote_path("/tmp/rsk-stage.abCD1234/file.tar.gz").is_ok());
        for x in [
            "/etc/passwd",
            "/tmp/rsk-stage.x/../etc",
            "/tmp/rsk-stage.x;id",
        ] {
            assert!(assert_remote_path(x).is_err());
        }
    }
}

#[cfg(test)]
mod failure_tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn missing_system_openssh_is_an_error() {
        let empty = std::env::temp_dir().join(format!("rsk-noopenssh-{}", std::process::id()));
        let error = system_openssh(Some(empty.into()), "ssh").unwrap_err();
        assert!(error.to_string().contains("OpenSSH Client"), "{error}");
        assert!(system_openssh(None, "ssh").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn every_tool_comes_from_system32_or_not_at_all() {
        let root = std::env::temp_dir().join(format!("rsk-tools-{}", std::process::id()));
        let dir = root.join("System32").join("OpenSSH");
        fs::create_dir_all(&dir).unwrap();
        for name in ["ssh", "sftp", "ssh-keygen", "ssh-keyscan"] {
            assert!(system_openssh(Some(root.clone().into()), name).is_err());
            let exe = dir.join(format!("{name}.exe"));
            fs::write(&exe, b"").unwrap();
            assert_eq!(
                system_openssh(Some(root.clone().into()), name).unwrap(),
                exe
            );
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn unreachable_host_is_not_reported_as_a_pin_mismatch() {
        let dir = std::env::temp_dir().join(format!("rsk-probe-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        // Nothing listens on port 1.
        let ssh = Ssh {
            target: Target {
                host: "127.0.0.1".into(),
                port: 1,
                username: "nobody".into(),
                fingerprint: format!("SHA256:{}", "A".repeat(43)),
            },
            dir: dir.clone(),
        };
        let result = ssh.probe_host_key();
        let _ = fs::remove_dir_all(&dir);
        let error = result.expect_err("no host key was read").to_string();
        assert!(error.contains("Could not read the SSH host key"), "{error}");
    }
}

#[cfg(test)]
mod sudo_tests {
    use super::*;

    #[test]
    fn password_command_shuts_stdin_for_the_script() {
        assert_eq!(
            sudo_command(&["bash", "/x.sh"], true, false),
            "'env' 'LC_ALL=C' 'sudo' '-S' '-k' '-p' '' '--' 'sh' '-c' 'exec </dev/null; exec \"$@\"' 'sh' 'bash' '/x.sh'"
        );
    }
    #[test]
    fn command_without_password_uses_sudo_n() {
        assert_eq!(
            sudo_command(&["bash", "/x.sh"], false, false),
            "'env' 'LC_ALL=C' 'sudo' '-n' '--' 'bash' '/x.sh'"
        );
    }
    #[test]
    fn install_is_wrapped_in_timeout() {
        for password in [true, false] {
            let command = sudo_command(&["bash", "/x.sh"], password, true);
            assert!(
                command.contains("'--' 'timeout' '--kill-after=60' '1800' "),
                "{command}"
            );
        }
    }
    #[test]
    fn sudo_failures_are_recognised() {
        for stderr in [
            "sudo: no password was provided\nsudo: 1 incorrect password attempt\n",
            "Sorry, try again.\nsudo: 1 incorrect password attempt\n",
        ] {
            assert_eq!(
                sudo_failure(stderr),
                Some("sudo authentication failed"),
                "{stderr}"
            );
        }
        let needed = sudo_failure("sudo: a password is required\n").unwrap();
        assert!(needed.contains("--sudo-password-stdin"), "{needed}");
        assert_eq!(sudo_failure("FAIL: RADIUS is not listening"), None);
    }
}
