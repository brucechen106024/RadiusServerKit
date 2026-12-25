//! SSH target validation and the two stored operator profiles.
use crate::{hex, random_hex};
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf};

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

#[cfg(test)]
mod tests {
    use super::*;

    fn target(host: &str, key: char) -> Target {
        Target {
            host: host.into(),
            fingerprint: format!("SHA256:{}", key.to_string().repeat(43)),
            ..crate::testing::target()
        }
    }

    #[test]
    fn an_ordinary_target_is_accepted() {
        assert!(target("192.0.2.1", 'A').validate().is_ok());
    }
    #[test]
    fn a_host_that_could_inject_is_refused() {
        for h in ["-oProxyCommand=x", "host;id", "a b", "host\nx", "host/x"] {
            assert!(target(h, 'A').validate().is_err());
        }
    }
    #[test]
    fn a_target_without_a_fingerprint_is_refused() {
        let mut t = target("192.0.2.1", 'A');
        t.fingerprint = "".into();
        assert!(t.validate().is_err());
    }
    #[test]
    fn a_profile_changed_after_review_is_refused() {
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
    #[test]
    fn a_malformed_pin_user_or_port_is_refused() {
        let good = target("192.0.2.1", 'A');
        let pins = [
            format!("SHA256:{}", "A".repeat(42)),
            format!("SHA256:{}", "A".repeat(44)),
            format!("SHA256:{}=", "A".repeat(42)),
            format!("MD5:{}", "A".repeat(43)),
        ];
        for fingerprint in pins {
            let bad = Target {
                fingerprint: fingerprint.clone(),
                ..good.clone()
            };
            assert!(bad.validate().is_err(), "{fingerprint}");
        }
        for username in ["", "-l", "1abc", "a b", "a;id"] {
            let bad = Target {
                username: username.into(),
                ..good.clone()
            };
            assert!(bad.validate().is_err(), "{username}");
        }
        assert!(Target { port: 0, ..good }.validate().is_err());
    }
}
