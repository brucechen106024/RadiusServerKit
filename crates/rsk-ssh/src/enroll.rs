//! First contact with a target: match its host key, then install the profile's key.
use crate::{
    client::LIMITS,
    hostkey::{fingerprint_of, matching_keys, pinned},
    openssh::openssh,
    Ssh,
};
use anyhow::{bail, Context, Result};
use rsk_core::{
    capture_deadline, random_hex, remote_command, set_mode, Outcome, SudoPassword, Target,
};
use std::{fs, path::Path, path::PathBuf, process::Command, time::Duration};

/// Adds the public key `$1` to the account unless it is already there.
const APPEND_KEY: &str = r#"umask 077; mkdir -p "$HOME/.ssh"; chmod 700 "$HOME/.ssh"; touch "$HOME/.ssh/authorized_keys"; chmod 600 "$HOME/.ssh/authorized_keys"; grep -Fqx -- "$1" "$HOME/.ssh/authorized_keys" || printf '%s\n' "$1" >> "$HOME/.ssh/authorized_keys""#;

/// The variable through which the program named by SSH_ASKPASS receives the password.
pub const ASKPASS_SECRET: &str = "RSK_ASKPASS_SECRET";
/// How long to wait for a server that is only asked for its host key.
const PROBE_LIMIT: Duration = Duration::from_secs(30);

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
    /// What the server offers: ssh-keyscan's lines, or ssh's own when the scan finds nothing.
    fn offered_keys(&self, tools: &dyn Tools, kind: &[&str]) -> Result<String> {
        let result = tools.run(
            openssh("ssh-keyscan")?
                .arg("-T")
                .arg("5")
                .args(kind)
                .arg("-p")
                .arg(self.target.port.to_string())
                .arg(&self.target.host),
        )?;
        // Windows OpenSSH 9.5 ssh-keyscan cannot negotiate with newer servers and returns no keys.
        if result
            .stdout
            .lines()
            .all(|l| l.starts_with('#') || l.trim().is_empty())
        {
            return self.probe_host_key(tools);
        }
        Ok(result.stdout)
    }
    /// Match an out-of-band fingerprint. ssh-keyscan is never accepted merely because it returned a key.
    pub fn enroll(&self, build: bool) -> Result<()> {
        self.enroll_with(&System(self.limits.command), build, None)
    }
    /// Like `enroll`, for a caller without a console. This program must answer OpenSSH's
    /// password prompt when it is started with `ASKPASS_SECRET` set.
    pub fn enroll_with_password(&self, build: bool, password: &SudoPassword) -> Result<()> {
        self.enroll_with(&System(self.limits.command), build, Some(password))
    }
    fn enroll_with(
        &self,
        tools: &dyn Tools,
        build: bool,
        password: Option<&SudoPassword>,
    ) -> Result<()> {
        // Refused before anything runs: an environment variable holds text.
        let line = password.map(SudoPassword::line);
        let secret = match &line {
            Some(line) => Some(
                std::str::from_utf8(line)
                    .context("The password is not valid text")?
                    .trim_end_matches('\n'),
            ),
            None => None,
        };
        if self.known().exists() {
            if !pinned(&self.known(), &self.target.fingerprint, self.limits.local)? {
                bail!(
                    "Existing pin differs; review and remove old profile manually: {}",
                    self.dir.display()
                );
            }
        } else {
            let candidates = self.offered_keys(tools, &[])?;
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
        // The console login leaves the password prompt to OpenSSH itself.
        let mut cmd = openssh("ssh")?;
        self.options(&mut cmd, false, false)?;
        if secret.is_some() {
            // A wrong password is tried once, so that the account is not locked out.
            cmd.arg("-o").arg("NumberOfPasswordPrompts=1");
        }
        cmd.arg("-T")
            .arg(self.host())
            .arg(remote_command(&["sh", "-c", APPEND_KEY, "sh", public]));
        match (password, secret) {
            (Some(password), Some(secret)) => {
                // ssh takes the password from this program, never from an argument or a file.
                askpass(&mut cmd, &std::env::current_exe()?, secret)?;
                let out = tools.run(&mut cmd)?;
                // 255 is ssh's own failure; any other code comes from the server's script.
                if out.exit_code == 255 && out.stderr.contains("Permission denied") {
                    bail!("Enrollment login failed: check the user name and password");
                }
                if out.exit_code != 0 {
                    let why = password.redact(out.stderr.trim());
                    bail!("Enrollment login failed: {why}");
                }
            }
            _ => {
                if !tools.login(&mut cmd)? {
                    bail!("Enrollment login failed");
                }
            }
        }
        tools
            .run(&mut self.command(&["id"], false)?)?
            .ensure("Key authentication verification")?;
        tools.save(&self.target, build)?;
        Ok(())
    }
}

/// Makes `cmd` take the password from `program`, started with `ASKPASS_SECRET` set.
///
/// Windows OpenSSH (9.5) cannot start it by an absolute path with non-ASCII characters in it, such
/// as under a Chinese folder. So `cmd` runs in the program's folder and names it from there; the
/// paths it is given otherwise must therefore be absolute, as the profile's are.
fn askpass(cmd: &mut Command, program: &Path, secret: &str) -> Result<()> {
    let (Some(folder), Some(name)) = (program.parent(), program.file_name()) else {
        bail!("Cannot locate this program");
    };
    cmd.current_dir(folder)
        .env("SSH_ASKPASS", Path::new(".").join(name))
        .env("SSH_ASKPASS_REQUIRE", "force")
        .env(ASKPASS_SECRET, secret);
    Ok(())
}

/// The fingerprint of the ed25519 key the server offers, for the user to compare on its console.
/// Nothing is logged in to, trusted or kept.
pub fn offered_fingerprint(host: &str, username: &str, port: u16) -> Result<String> {
    let base = std::env::temp_dir();
    offered_in(&System(PROBE_LIMIT), &base, host, username, port)
}
/// A directory of its own for the files the tools write, removed however the look ends.
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn offered_in(
    tools: &dyn Tools,
    base: &Path,
    host: &str,
    username: &str,
    port: u16,
) -> Result<String> {
    let target = Target {
        host: host.into(),
        username: username.into(),
        port,
        // None is known yet; this one only lets the rest be validated.
        fingerprint: format!("SHA256:{}", "A".repeat(43)),
    };
    target.validate()?;
    let scratch = Scratch(base.join(format!("rsk-probe-{}", random_hex(8))));
    fs::create_dir(&scratch.0)?;
    set_mode(&scratch.0, 0o700)?;
    let ssh = Ssh {
        target,
        dir: scratch.0.clone(),
        limits: LIMITS,
    };
    let offered = ssh.offered_keys(tools, &["-t", "ed25519"])?;
    for line in offered.lines() {
        if line.split_whitespace().nth(1) == Some("ssh-ed25519") {
            if let Some(fingerprint) = fingerprint_of(line, ssh.limits.local)? {
                return Ok(fingerprint);
            }
        }
    }
    bail!("Could not read the SSH host key; check the address, port and sshd")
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
    use rsk_core::{testing::TempDir, SudoPassword};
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
        /// Every argument of every command, and the environment each one was given.
        args: RefCell<Vec<String>>,
        envs: RefCell<Vec<(String, String, String)>>,
        /// What the captured password login ends with: exit code and standard error.
        refused: Option<(i32, &'static str)>,
        login_args: RefCell<Vec<String>>,
        /// The working folders that commands were given.
        folders: RefCell<Vec<PathBuf>>,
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
            self.args.borrow_mut().extend(args.iter().cloned());
            if let Some(folder) = cmd.get_current_dir() {
                self.folders.borrow_mut().push(folder.to_path_buf());
            }
            for (key, value) in cmd.get_envs() {
                self.envs.borrow_mut().push((
                    what.into(),
                    key.to_string_lossy().into_owned(),
                    value.unwrap_or_default().to_string_lossy().into_owned(),
                ));
            }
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
                "login" => {
                    *self.login_args.borrow_mut() = args;
                    if let Some((exit_code, stderr)) = self.refused {
                        return Ok(Outcome {
                            exit_code,
                            stdout: String::new(),
                            stderr: stderr.into(),
                        });
                    }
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

    const SECRET: &str = "s3cret pass!";
    fn password() -> SudoPassword {
        SudoPassword::new(SECRET.as_bytes().to_vec()).unwrap()
    }
    #[test]
    fn the_password_reaches_ssh_through_its_environment_only() {
        let (_dir, ssh, line) = profile();
        let tools = Fake {
            scanned: line,
            ..Fake::default()
        };
        ssh.enroll_with(&tools, false, Some(&password())).unwrap();
        assert_eq!(tools.ran(), ["scan", "keygen", "login", "verify"]);
        let args = tools.args.borrow();
        assert!(!args.iter().any(|a| a.contains(SECRET)), "{args:?}");
        // A bare name from the program's own folder: see `askpass`.
        let exe = std::env::current_exe().unwrap();
        let name = Path::new(".").join(exe.file_name().unwrap());
        assert_eq!(
            tools.folders.borrow().as_slice(),
            [exe.parent().unwrap().to_path_buf()]
        );
        let mut envs = tools.envs.borrow().clone();
        envs.sort();
        let env = |key: &str, value: &str| ("login".to_string(), key.into(), value.into());
        assert_eq!(
            envs,
            [
                env("RSK_ASKPASS_SECRET", SECRET),
                env("SSH_ASKPASS", &name.to_string_lossy()),
                env("SSH_ASKPASS_REQUIRE", "force"),
            ]
        );
        assert_eq!(*tools.saved.borrow(), [false]);
    }
    #[cfg(windows)]
    #[test]
    fn openssh_can_start_the_askpass_program_from_any_folder() {
        let temp = TempDir::new().unwrap();
        let key = temp.path().join("locked");
        capture_deadline(
            openssh("ssh-keygen")
                .unwrap()
                .args(["-q", "-t", "ed25519", "-N", "passphrase", "-f"])
                .arg(&key),
            b"",
            Duration::from_secs(60),
        )
        .unwrap()
        .ensure("keygen")
        .unwrap();
        // A program that answers with the passphrase. A copy of a system one says nothing that
        // tells whether it ran, and the program OpenSSH is given here is an .exe.
        let source = temp.path().join("answers.rs");
        fs::write(&source, r#"fn main() { println!("passphrase"); }"#).unwrap();
        let answers = temp.path().join("answers.exe");
        capture_deadline(
            Command::new("rustc").arg(&source).arg("-o").arg(&answers),
            b"",
            Duration::from_secs(300),
        )
        .unwrap()
        .ensure("compile the askpass stand-in")
        .unwrap();
        for folder in ["plain", "with space", "\u{7a7a} \u{767d}"] {
            let folder = temp.path().join(folder);
            fs::create_dir(&folder).unwrap();
            let program = folder.join("radius ctl.exe");
            fs::copy(&answers, &program).unwrap();
            let mut cmd = openssh("ssh-keygen").unwrap();
            cmd.arg("-y").arg("-f").arg(&key);
            askpass(&mut cmd, &program, "unused").unwrap();
            let out = capture_deadline(&mut cmd, b"", Duration::from_secs(60)).unwrap();
            // The key opens only if the program was started and its answer read.
            assert_eq!(out.exit_code, 0, "{folder:?}: {}", out.stderr);
            assert!(out.stdout.starts_with("ssh-ed25519 "), "{}", out.stdout);
        }
    }
    #[test]
    fn a_password_login_tries_the_password_once() {
        let (_dir, ssh, line) = profile();
        let tools = Fake {
            scanned: line,
            ..Fake::default()
        };
        ssh.enroll_with(&tools, false, Some(&password())).unwrap();
        let args = tools.login_args.borrow();
        let at = args.iter().position(|a| a == "NumberOfPasswordPrompts=1");
        assert!(at.is_some_and(|at| args[at - 1] == "-o"), "{args:?}");
    }
    #[test]
    fn a_refused_password_is_reported_and_saves_nothing() {
        let (_dir, ssh, line) = profile();
        let tools = Fake {
            scanned: line,
            refused: Some((255, "u@h: Permission denied (publickey,password).\n")),
            ..Fake::default()
        };
        let error = ssh
            .enroll_with(&tools, false, Some(&password()))
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "Enrollment login failed: check the user name and password"
        );
        assert!(tools.saved.borrow().is_empty());
        assert_eq!(tools.ran(), ["scan", "keygen", "login"]);
    }
    #[test]
    fn another_login_failure_says_why_without_the_password() {
        // The second is the server's own script failing, not a refused password.
        for (exit, stderr) in [
            (255, "connect to host h: Connection refused s3cret pass!"),
            (1, "mkdir: Permission denied s3cret pass!"),
        ] {
            let (_dir, ssh, line) = profile();
            let tools = Fake {
                scanned: line,
                refused: Some((exit, stderr)),
                ..Fake::default()
            };
            let error = ssh
                .enroll_with(&tools, false, Some(&password()))
                .unwrap_err()
                .to_string();
            let why = stderr.replace(SECRET, "[redacted]");
            assert_eq!(error, format!("Enrollment login failed: {why}"));
            assert!(tools.saved.borrow().is_empty());
        }
    }
    #[test]
    fn a_password_that_cannot_be_passed_on_stops_before_anything_runs() {
        let (_dir, ssh, _) = profile();
        let tools = Fake::default();
        let password = SudoPassword::new(vec![0xff, 0xfe]).unwrap();
        assert!(ssh.enroll_with(&tools, false, Some(&password)).is_err());
        assert!(tools.ran().is_empty());
    }
    #[test]
    fn an_offered_fingerprint_is_read_without_keeping_anything() {
        let dir = TempDir::new().unwrap();
        let (line, fingerprint) = key(dir.path(), "server");
        let base = TempDir::new().unwrap();
        for (scanned, probed, ran) in [
            (line.clone(), String::new(), &["scan"][..]),
            (
                "# banner only\n".into(),
                line.clone(),
                &["scan", "probe"][..],
            ),
        ] {
            let tools = Fake {
                scanned,
                probed,
                ..Fake::default()
            };
            let offered = offered_in(&tools, base.path(), "192.0.2.1", "nobody", 22);
            assert_eq!(offered.unwrap(), fingerprint);
            assert_eq!(tools.ran(), ran);
            // No known_hosts, key or profile is left.
            assert!(tools.saved.borrow().is_empty());
            assert_eq!(fs::read_dir(base.path()).unwrap().count(), 0);
        }
    }
    #[test]
    fn a_server_that_offers_no_key_leaves_nothing_behind() {
        let base = TempDir::new().unwrap();
        let tools = Fake::default();
        let error = offered_in(&tools, base.path(), "192.0.2.1", "nobody", 22).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Could not read the SSH host key"),
            "{error}"
        );
        assert_eq!(fs::read_dir(base.path()).unwrap().count(), 0);
        // An address that could be taken for an option is never handed to a tool.
        let tools = Fake::default();
        assert!(offered_in(&tools, base.path(), "-oProxyCommand=x", "nobody", 22).is_err());
        assert!(tools.ran().is_empty());
    }
    #[test]
    fn a_changed_fingerprint_says_where_the_old_record_is() {
        let (dir, ssh, _) = profile();
        fs::write(ssh.known(), key(dir.path(), "other").0).unwrap();
        let error = ssh
            .enroll_with(&Fake::default(), false, Some(&password()))
            .unwrap_err()
            .to_string();
        assert!(error.contains("Existing pin differs"), "{error}");
        let place = ssh.dir.display().to_string();
        assert!(error.contains(&place), "{error}");
    }
    #[test]
    fn a_matching_server_is_enrolled_and_saved_after_the_key_works() {
        let (_dir, ssh, line) = profile();
        let tools = Fake {
            scanned: line,
            ..Fake::default()
        };
        ssh.enroll_with(&tools, true, None).unwrap();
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
        ssh.enroll_with(&tools, false, None).unwrap();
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
        assert!(ssh.enroll_with(&tools, false, None).is_err());
        assert_eq!(tools.ran(), ["scan"]);
        assert!(!ssh.known().exists() && tools.saved.borrow().is_empty());
    }
    #[test]
    fn an_existing_pin_is_kept_or_stops_the_enrollment() {
        let (dir, ssh, line) = profile();
        fs::write(ssh.known(), &line).unwrap();
        let tools = Fake::default();
        ssh.enroll_with(&tools, false, None).unwrap();
        assert_eq!(tools.ran(), ["keygen", "login", "verify"]);

        let other = key(dir.path(), "other").0;
        fs::write(ssh.known(), &other).unwrap();
        let tools = Fake {
            scanned: line,
            ..Fake::default()
        };
        let error = ssh.enroll_with(&tools, false, None).unwrap_err();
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
        ssh.enroll_with(&tools, false, None).unwrap();
        fs::write(ssh.key(), "first key").unwrap();
        ssh.enroll_with(&tools, false, None).unwrap();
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
            assert!(ssh.enroll_with(&tools, false, None).is_err(), "{step}");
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
            assert!(ssh.enroll_with(&tools, false, None).is_err(), "{public:?}");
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
        let error = ssh.enroll_with(&tools, false, None).unwrap_err();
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
            assert!(ssh.enroll_with(&tools, false, None).is_err(), "{tool}");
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
        assert!(ssh.enroll_with(&tools, false, None).is_err());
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
