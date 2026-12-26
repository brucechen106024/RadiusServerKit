//! First contact with a target: match its host key, then install the profile's key.
use crate::{
    hostkey::{matching_keys, pinned},
    openssh::openssh,
    Ssh,
};
use anyhow::{bail, Result};
use rsk_core::{capture_deadline, remote_command, set_mode, Outcome, Target};
#[cfg(windows)]
use std::path::Path;
use std::{fs, process::Command};

/// Adds the public key `$1` to the account unless it is already there.
const APPEND_KEY: &str = r#"umask 077; mkdir -p "$HOME/.ssh"; chmod 700 "$HOME/.ssh"; touch "$HOME/.ssh/authorized_keys"; chmod 600 "$HOME/.ssh/authorized_keys"; grep -Fqx -- "$1" "$HOME/.ssh/authorized_keys" || printf '%s\n' "$1" >> "$HOME/.ssh/authorized_keys""#;

/// The local programs and the profile store that enrollment uses; replaced in tests.
trait Tools {
    fn run(&self, cmd: &mut Command) -> Result<Outcome>;
    /// Runs on the console, so that OpenSSH can prompt for the password.
    fn login(&self, cmd: &mut Command) -> Result<bool>;
    fn save(&self, target: &Target, build: bool) -> Result<()>;
}
struct System(std::time::Duration);
impl Tools for System {
    fn run(&self, cmd: &mut Command) -> Result<Outcome> {
        capture_deadline(cmd, b"", self.0)
    }
    fn login(&self, cmd: &mut Command) -> Result<bool> {
        Ok(cmd.status()?.success())
    }
    fn save(&self, target: &Target, build: bool) -> Result<()> {
        rsk_core::save_target(target, build)
    }
}

impl Ssh {
    /// Read the offered host key with ssh itself, without authenticating. The result is only a
    /// candidate: enroll() keeps it solely when it matches the out-of-band fingerprint.
    fn probe_host_key(&self, tools: &dyn Tools) -> Result<String> {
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
        let ran = tools.run(cmd.arg("-T").arg(self.host()).arg("exit"));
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
        self.enroll_with(&System(self.limits.command), build)
    }
    fn enroll_with(&self, tools: &dyn Tools, build: bool) -> Result<()> {
        if self.known().exists() {
            if !pinned(&self.known(), &self.target.fingerprint, self.limits.local)? {
                bail!("Existing pin differs; review and remove old profile manually");
            }
        } else {
            let result = tools.run(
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
                candidates = self.probe_host_key(tools)?;
            }
            let keys = matching_keys(&candidates, &self.target, self.limits.local)?;
            fs::write(self.known(), keys)?;
        }
        if !self.key().exists() {
            tools
                .run(
                    openssh("ssh-keygen")?
                        .args(["-t", "ed25519", "-N", "", "-C", "RadiusServerKit"])
                        .arg("-f")
                        .arg(self.key()),
                )?
                .ensure("generate key")?;
            set_mode(&self.key(), 0o600)?;
            #[cfg(windows)]
            if let Err(error) = protect(tools, &self.key()) {
                // Left behind, a later enrollment would take it for a protected key.
                fs::remove_file(self.key())?;
                return Err(error);
            }
        }
        let public = fs::read_to_string(self.key().with_extension("pub"))?;
        let public = public.trim();
        if !public.starts_with("ssh-ed25519 ") || public.contains('\n') || public.contains('\r') {
            bail!("Unexpected public key format");
        }
        // First password is entered directly into OpenSSH's console prompt.
        let mut cmd = openssh("ssh")?;
        self.options(&mut cmd, false, false)?;
        cmd.arg("-T")
            .arg(self.host())
            .arg(remote_command(&["sh", "-c", APPEND_KEY, "sh", public]));
        if !tools.login(&mut cmd)? {
            bail!("Enrollment login failed");
        }
        tools
            .run(&mut self.command(&["id"], false)?)?
            .ensure("Key authentication verification")?;
        tools.save(&self.target, build)?;
        Ok(())
    }
}

/// Restricts the private key to the current Windows account.
#[cfg(windows)]
fn protect(tools: &dyn Tools, key: &Path) -> Result<()> {
    let who = tools
        .run(&mut Command::new("whoami"))?
        .ensure("Windows account")?
        .stdout
        .trim()
        .to_string();
    let grant = format!("{who}:F");
    let out =
        tools.run(
            Command::new("icacls")
                .arg(key)
                .args(["/inheritance:r", "/grant:r", &grant]),
        )?;
    if out.exit_code != 0 {
        bail!("Could not protect private key ACL");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{client::tests::ssh, hostkey::tests::key};
    use rsk_core::testing::TempDir;
    use std::{cell::RefCell, path::PathBuf};

    /// Plays the local tools. It records what ran and writes the files the real tools would write.
    #[derive(Default)]
    struct Fake {
        ran: RefCell<Vec<String>>,
        saved: RefCell<Vec<bool>>,
        /// What the server offers to ssh-keyscan and to the probe.
        scanned: String,
        probed: String,
        /// Commands whose description contains this fail.
        failing: Option<&'static str>,
        /// This one does not finish at all, as when it runs past its deadline.
        hanging: Option<&'static str>,
        public_key: Option<&'static str>,
    }
    impl Fake {
        fn record(&self, cmd: &Command) -> (String, Vec<String>) {
            let program = PathBuf::from(cmd.get_program());
            let name = program.file_stem().unwrap().to_string_lossy().into_owned();
            let args: Vec<String> = cmd
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            let what = match name.as_str() {
                "ssh" if args.iter().any(|a| a == "StrictHostKeyChecking=accept-new") => "probe",
                "ssh" if args.last().unwrap().starts_with("'id'") => "verify",
                "ssh" => "login",
                "ssh-keyscan" => "scan",
                "ssh-keygen" => "keygen",
                other => other,
            };
            self.ran.borrow_mut().push(what.into());
            (what.into(), args)
        }
        fn fails(&self, what: &str) -> bool {
            self.failing == Some(what)
        }
        fn ran(&self) -> Vec<String> {
            let acl = ["whoami", "icacls"];
            let ran = self.ran.borrow();
            ran.iter()
                .filter(|x| !acl.contains(&x.as_str()))
                .cloned()
                .collect()
        }
    }
    impl Tools for Fake {
        fn run(&self, cmd: &mut Command) -> Result<Outcome> {
            let (what, args) = self.record(cmd);
            if self.hanging == Some(what.as_str()) {
                bail!("Operation timed out; remote state unknown");
            }
            let mut stdout = String::new();
            match what.as_str() {
                "scan" => stdout = self.scanned.clone(),
                "probe" => {
                    let file = args
                        .iter()
                        .find_map(|a| a.strip_prefix("UserKnownHostsFile=\""))
                        .unwrap();
                    fs::write(file.trim_end_matches('"'), &self.probed)?;
                }
                "keygen" => {
                    let path = PathBuf::from(args.last().unwrap());
                    fs::write(&path, "private")?;
                    let public = self.public_key.unwrap_or("ssh-ed25519 AAAA test");
                    fs::write(path.with_extension("pub"), public)?;
                }
                _ => {}
            }
            Ok(Outcome {
                exit_code: i32::from(self.fails(&what)),
                stdout,
                stderr: String::new(),
            })
        }
        fn login(&self, cmd: &mut Command) -> Result<bool> {
            let (what, args) = self.record(cmd);
            // The password login is what installs the profile's key on the server.
            let remote = args.last().unwrap();
            assert!(
                remote.contains(">> \"$HOME/.ssh/authorized_keys\""),
                "{remote}"
            );
            assert!(remote.ends_with("'ssh-ed25519 AAAA test'"), "{remote}");
            Ok(!self.fails(&what))
        }
        fn save(&self, _: &Target, build: bool) -> Result<()> {
            self.saved.borrow_mut().push(build);
            Ok(())
        }
    }
    /// A profile pinned to a throwaway server key, and that key as a scanned line.
    fn profile() -> (TempDir, Ssh, String) {
        let dir = TempDir::new().unwrap();
        let (line, fingerprint) = key(dir.path(), "server");
        let mut ssh = ssh(&dir, "192.0.2.1");
        ssh.target.fingerprint = fingerprint;
        (dir, ssh, line)
    }

    #[test]
    fn a_matching_server_is_enrolled_and_saved_after_the_key_works() {
        let (_dir, ssh, line) = profile();
        let tools = Fake {
            scanned: line,
            ..Fake::default()
        };
        ssh.enroll_with(&tools, true).unwrap();
        assert_eq!(tools.ran(), ["scan", "keygen", "login", "verify"]);
        assert_eq!(*tools.saved.borrow(), [true]);
        assert!(ssh.known().is_file());
    }
    #[test]
    fn a_scan_without_keys_falls_back_to_the_probe() {
        let (_dir, ssh, line) = profile();
        let tools = Fake {
            scanned: "# banner only\n".into(),
            probed: line,
            ..Fake::default()
        };
        ssh.enroll_with(&tools, false).unwrap();
        assert_eq!(tools.ran()[..2], ["scan", "probe"]);
        assert_eq!(*tools.saved.borrow(), [false]);
    }
    #[test]
    fn another_servers_key_is_not_pinned() {
        let (dir, ssh, _) = profile();
        let tools = Fake {
            scanned: key(dir.path(), "other").0,
            ..Fake::default()
        };
        assert!(ssh.enroll_with(&tools, false).is_err());
        assert_eq!(tools.ran(), ["scan"]);
        assert!(!ssh.known().exists() && tools.saved.borrow().is_empty());
    }
    #[test]
    fn an_existing_pin_is_kept_or_stops_the_enrollment() {
        let (dir, ssh, line) = profile();
        fs::write(ssh.known(), &line).unwrap();
        let tools = Fake::default();
        ssh.enroll_with(&tools, false).unwrap();
        assert_eq!(tools.ran(), ["keygen", "login", "verify"]);

        let other = key(dir.path(), "other").0;
        fs::write(ssh.known(), &other).unwrap();
        let tools = Fake {
            scanned: line,
            ..Fake::default()
        };
        let error = ssh.enroll_with(&tools, false).unwrap_err();
        assert!(
            error.to_string().contains("Existing pin differs"),
            "{error}"
        );
        assert!(tools.ran().is_empty());
        assert_eq!(fs::read_to_string(ssh.known()).unwrap(), other);
    }
    #[test]
    fn enrolling_again_keeps_the_same_key() {
        let (_dir, ssh, line) = profile();
        let tools = Fake {
            scanned: line,
            ..Fake::default()
        };
        ssh.enroll_with(&tools, false).unwrap();
        fs::write(ssh.key(), "first key").unwrap();
        ssh.enroll_with(&tools, false).unwrap();
        assert_eq!(fs::read_to_string(ssh.key()).unwrap(), "first key");
        assert_eq!(tools.ran().iter().filter(|x| *x == "keygen").count(), 1);
    }
    #[test]
    fn nothing_is_saved_until_the_key_has_logged_in() {
        for step in ["keygen", "login", "verify"] {
            let (_dir, ssh, line) = profile();
            let tools = Fake {
                scanned: line,
                failing: Some(step),
                ..Fake::default()
            };
            assert!(ssh.enroll_with(&tools, false).is_err(), "{step}");
            assert!(tools.saved.borrow().is_empty(), "{step}");
        }
    }
    #[test]
    fn an_unexpected_public_key_is_never_sent() {
        for public in ["ssh-rsa AAAA", "ssh-ed25519 AAAA\nssh-ed25519 BBBB"] {
            let (_dir, ssh, line) = profile();
            let tools = Fake {
                scanned: line,
                public_key: Some(public),
                ..Fake::default()
            };
            assert!(ssh.enroll_with(&tools, false).is_err(), "{public:?}");
            assert!(!tools.ran().contains(&"login".to_string()));
        }
    }
    #[test]
    fn the_pin_check_of_a_scanned_key_is_given_up_on() {
        let (_dir, mut ssh, line) = profile();
        ssh.limits.local = std::time::Duration::ZERO;
        let tools = Fake {
            scanned: line,
            ..Fake::default()
        };
        let error = ssh.enroll_with(&tools, false).unwrap_err();
        assert!(error.to_string().contains("timed out"), "{error}");
        assert!(!ssh.known().exists());
    }
    #[cfg(windows)]
    #[test]
    fn a_private_key_whose_protection_hangs_is_removed() {
        for tool in ["whoami", "icacls"] {
            let (_dir, ssh, line) = profile();
            let tools = Fake {
                scanned: line,
                hanging: Some(tool),
                ..Fake::default()
            };
            assert!(ssh.enroll_with(&tools, false).is_err(), "{tool}");
            assert!(!ssh.key().exists(), "{tool}");
        }
    }
    #[test]
    fn an_enrollment_tool_that_hangs_is_given_up_on() {
        let mut cmd = rsk_core::testing::shell("ping -n 30 127.0.0.1", "sleep 30");
        let error = System(std::time::Duration::from_millis(300))
            .run(&mut cmd)
            .unwrap_err();
        assert!(error.to_string().contains("timed out"), "{error}");
    }
    #[cfg(windows)]
    #[test]
    fn a_private_key_that_cannot_be_protected_is_removed() {
        let (_dir, ssh, line) = profile();
        let tools = Fake {
            scanned: line,
            failing: Some("icacls"),
            ..Fake::default()
        };
        assert!(ssh.enroll_with(&tools, false).is_err());
        assert!(!ssh.key().exists());
        assert!(!tools.ran().contains(&"login".to_string()));
    }
    #[test]
    fn unreachable_host_is_not_reported_as_a_pin_mismatch() {
        let dir = TempDir::new().unwrap();
        // Nothing listens on port 1.
        let mut ssh = ssh(&dir, "127.0.0.1");
        ssh.target.port = 1;
        let result = ssh.probe_host_key(&System(std::time::Duration::from_secs(60)));
        let error = result.expect_err("no host key was read").to_string();
        assert!(error.contains("Could not read the SSH host key"), "{error}");
    }
    #[cfg(unix)]
    #[test]
    fn the_key_is_added_to_the_server_only_once() {
        let home = TempDir::new().unwrap();
        for _ in 0..2 {
            let status = Command::new("sh")
                .args(["-c", APPEND_KEY, "sh", "ssh-ed25519 AAAA test"])
                .env("HOME", home.path())
                .status()
                .unwrap();
            assert!(status.success());
        }
        let keys = fs::read_to_string(home.path().join(".ssh/authorized_keys")).unwrap();
        assert_eq!(keys, "ssh-ed25519 AAAA test\n");
    }
}
