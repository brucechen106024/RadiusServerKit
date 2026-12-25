//! Shared contracts and operation restrictions. No Python runtime.
use anyhow::{anyhow, bail, Context, Result};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

mod process;
mod sudo;
pub mod ui;
pub use process::capture_deadline;
pub use sudo::{SudoAuth, SudoPassword};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Target {
    pub host: String,
    pub username: String,
    pub port: u16,
    pub fingerprint: String,
}
impl Target {
    pub fn validate(&self) -> Result<()> {
        let host = &self.host;
        let user = &self.username;
        if host.is_empty()
            || host.len() > 253
            || !host.as_bytes()[0].is_ascii_alphanumeric()
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".:-_".contains(&b))
            || (host.contains(':') && host.parse::<std::net::Ipv6Addr>().is_err())
        {
            bail!("Invalid host (IPv6 starting with :: is not supported in alpha)");
        }
        if user.is_empty()
            || user.len() > 64
            || !(user.as_bytes()[0].is_ascii_alphabetic() || user.starts_with('_'))
            || !user
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
            || self.port == 0
        {
            bail!("Invalid SSH username or port");
        }
        let fp = self
            .fingerprint
            .strip_prefix("SHA256:")
            .ok_or_else(|| anyhow!("Host fingerprint must be SHA256"))?;
        if fp.len() != 43
            || !fp
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+/".contains(&b))
        {
            bail!("Invalid SHA256 fingerprint");
        }
        Ok(())
    }
    pub fn id(&self) -> String {
        let s = format!("{}@{}:{}", self.username, self.host, self.port);
        hex(&Sha256::digest(s.as_bytes()))[..24].to_string()
    }
}
pub fn hex(b: &[u8]) -> String {
    b.iter()
        .map(|v| format!("{v:02x}"))
        .collect::<Vec<_>>()
        .join("")
}
pub fn random_hex(n: usize) -> String {
    let mut buf = vec![0; n];
    OsRng.fill_bytes(&mut buf);
    hex(&buf)
}
pub fn state_dir() -> Result<PathBuf> {
    let home = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .ok_or_else(|| anyhow!("No user state directory"))?;
    let p = PathBuf::from(home).join("RadiusServerKit");
    fs::create_dir_all(&p)?;
    Ok(p)
}
pub fn save_target(t: &Target, build: bool) -> Result<()> {
    t.validate()?;
    let p = state_dir()?.join(if build {
        "build-target.json"
    } else {
        "target.json"
    });
    let tmp = p.with_extension(format!("{}.tmp", random_hex(4)));
    fs::write(&tmp, serde_json::to_vec_pretty(t)?)?;
    // Windows rename cannot replace an existing file: retain original if removal fails.
    #[cfg(windows)]
    if p.exists() {
        fs::remove_file(&p)?;
    }
    fs::rename(tmp, p)?;
    Ok(())
}
pub fn load_target() -> Result<Target> {
    load_profile(false)
}
pub fn load_profile(build: bool) -> Result<Target> {
    let t: Target = serde_json::from_slice(
        &fs::read(state_dir()?.join(if build {
            "build-target.json"
        } else {
            "target.json"
        }))
        .context(if build {
            "Enroll a dedicated build target first"
        } else {
            "Enroll an SSH deployment target first"
        })?,
    )?;
    t.validate()?;
    Ok(t)
}
/// Bind the operation to the target actually shown to the operator.
pub fn verify_target_snapshot(reviewed: &Target, current: Target) -> Result<Target> {
    reviewed.validate()?;
    current.validate()?;
    if reviewed != &current {
        bail!("Target profile changed; review the current target before running");
    }
    Ok(current)
}

pub fn sha256_file(path: &Path) -> Result<String> {
    let mut f = fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut b = [0u8; 65536];
    loop {
        let n = f.read(&mut b)?;
        if n == 0 {
            break;
        }
        h.update(&b[..n]);
    }
    Ok(hex(&h.finalize()))
}
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}
pub fn remote_command(args: &[&str]) -> String {
    args.iter()
        .map(|x| shell_quote(x))
        .collect::<Vec<_>>()
        .join(" ")
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Outcome {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}
impl Outcome {
    pub fn ensure(self, label: &str) -> Result<Self> {
        if self.exit_code != 0 {
            bail!("{label}: exit {}; {}", self.exit_code, self.stderr.trim());
        }
        Ok(self)
    }
}
pub fn capture(cmd: &mut Command) -> Result<Outcome> {
    let out = cmd.output().context("Failed to start external tool")?;
    Ok(Outcome {
        exit_code: out.status.code().unwrap_or(1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}
pub fn capture_input(cmd: &mut Command, input: &[u8]) -> Result<Outcome> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stream = child
        .stdin
        .take()
        .ok_or_else(|| anyhow!("stdin unavailable"))?;
    stream.write_all(input)?;
    drop(stream);
    let out = child.wait_with_output()?;
    Ok(Outcome {
        exit_code: out.status.code().unwrap_or(1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Check,
    Status,
    Report,
    Deploy,
    Update,
    BuildLinux,
    LabPreflight,
    LabSetup,
    LabDirect,
    LabWired,
    LabWiredKeep,
    LabWireless,
    Test,
    Rollback,
    Repair,
    LabClean,
    Reset,
    Uninstall,
}
impl Operation {
    pub const ALL: [Self; 18] = [
        Self::Check,
        Self::Status,
        Self::BuildLinux,
        Self::Deploy,
        Self::Update,
        Self::LabPreflight,
        Self::LabSetup,
        Self::LabDirect,
        Self::LabWired,
        Self::LabWiredKeep,
        Self::LabWireless,
        Self::Test,
        Self::Report,
        Self::Rollback,
        Self::Repair,
        Self::LabClean,
        Self::Reset,
        Self::Uninstall,
    ];

    pub fn action(self) -> &'static str {
        match self {
            Self::Check => "check",
            Self::Status => "status",
            Self::Report => "report",
            Self::Deploy => "deploy",
            Self::Update => "update",
            Self::BuildLinux => "build-linux",
            Self::LabPreflight => "lab-preflight",
            Self::LabSetup => "lab-setup",
            Self::LabDirect => "lab-direct",
            Self::LabWired => "lab-wired",
            Self::LabWiredKeep => "lab-wired-keep",
            Self::LabWireless => "lab-wireless",
            Self::Test => "test",
            Self::Rollback => "rollback",
            Self::Repair => "repair",
            Self::LabClean => "lab-clean",
            Self::Reset => "reset",
            Self::Uninstall => "uninstall",
        }
    }
    pub fn parse(s: &str) -> Result<Self> {
        let s = s.replace('-', "_");
        Ok(serde_json::from_value(serde_json::Value::String(s))
            .context("Unknown fixed operation")?)
    }
    pub fn needs_confirmation(self) -> bool {
        matches!(
            self,
            Self::Deploy
                | Self::Update
                | Self::BuildLinux
                | Self::LabSetup
                | Self::LabDirect
                | Self::LabWired
                | Self::LabWiredKeep
                | Self::LabWireless
                | Self::Test
                | Self::Rollback
                | Self::Repair
                | Self::LabClean
                | Self::Reset
                | Self::Uninstall
        )
    }
    pub fn privileged(self) -> bool {
        !matches!(
            self,
            Self::Check | Self::Status | Self::Report | Self::BuildLinux
        )
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "UPPERCASE")]
pub enum Status {
    Pass,
    Fail,
    Blocked,
    Skipped,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Case {
    pub name: String,
    pub status: Status,
    pub detail: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub run_id: String,
    pub mode: String,
    pub status: Status,
    pub cases: Vec<Case>,
}
pub fn aggregate(cases: &[Case]) -> Status {
    if cases.iter().any(|c| c.status == Status::Fail) {
        Status::Fail
    } else if cases.is_empty()
        || cases
            .iter()
            .any(|c| matches!(&c.status, Status::Blocked | Status::Skipped))
    {
        Status::Blocked
    } else {
        Status::Pass
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn target() -> Target {
        Target {
            host: "192.168.1.20".into(),
            username: "ubuntu".into(),
            port: 22,
            fingerprint: format!("SHA256:{}", "A".repeat(43)),
        }
    }
    #[test]
    fn valid_target() {
        assert!(target().validate().is_ok());
    }
    #[test]
    fn injection_rejected() {
        for h in ["-oProxyCommand=x", "host;id", "a b", "host\nx", "host/x"] {
            let mut t = target();
            t.host = h.into();
            assert!(t.validate().is_err());
        }
    }
    #[test]
    fn pins_required() {
        let mut t = target();
        t.fingerprint = "".into();
        assert!(t.validate().is_err());
    }
    #[test]
    fn quote() {
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
    }
    #[test]
    fn confirmation() {
        assert!(Operation::Uninstall.needs_confirmation());
        assert!(!Operation::Check.needs_confirmation());
        assert!(Operation::parse("rm -rf /").is_err());
    }
    #[test]
    fn lab_setup_installs_only_after_confirmation() {
        let op = Operation::parse("lab-setup").expect("lab-setup is a fixed operation");
        assert_eq!(op.action(), "lab-setup");
        assert!(op.needs_confirmation() && op.privileged());
    }
    #[test]
    fn blocked_is_not_pass() {
        assert_eq!(aggregate(&[]), Status::Blocked);
    }
}

#[cfg(test)]
mod target_snapshot_tests {
    use super::*;

    fn target(host: &str, key: char) -> Target {
        Target {
            host: host.into(),
            username: "lab".into(),
            port: 22,
            fingerprint: format!("SHA256:{}", key.to_string().repeat(43)),
        }
    }

    #[test]
    fn rejects_changed_host_or_pin() {
        let reviewed = target("192.0.2.1", 'A');
        assert!(verify_target_snapshot(&reviewed, target("192.0.2.2", 'A')).is_err());
        assert!(verify_target_snapshot(&reviewed, target("192.0.2.1", 'B')).is_err());
        let mut changed_user = reviewed.clone();
        changed_user.username = "other".into();
        assert!(verify_target_snapshot(&reviewed, changed_user).is_err());
        let mut changed_port = reviewed.clone();
        changed_port.port = 2222;
        assert!(verify_target_snapshot(&reviewed, changed_port).is_err());
        assert_eq!(
            verify_target_snapshot(&reviewed, reviewed.clone()).unwrap(),
            reviewed
        );
    }
}
