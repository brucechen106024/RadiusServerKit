//! First contact with a target: match its host key, then install the profile's key.
use crate::{
    hostkey::{matching_keys, pinned},
    openssh::openssh,
    Ssh,
};
use anyhow::{bail, Result};
use rsk_core::{capture, remote_command, set_mode};
use std::fs;
#[cfg(windows)]
use std::process::Command;

impl Ssh {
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
            set_mode(&self.key(), 0o600)?;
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsk_core::Target;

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
