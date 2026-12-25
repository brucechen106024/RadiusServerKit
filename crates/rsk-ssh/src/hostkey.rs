//! The out-of-band host key pin: what counts as the expected server.
use crate::openssh::openssh;
use anyhow::{bail, Result};
use rsk_core::{capture, capture_input, Target};
use std::path::Path;

/// True only when the file holds at least one key and every key has the expected fingerprint.
pub(crate) fn pinned(known_hosts: &Path, fingerprint: &str) -> Result<bool> {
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
pub(crate) fn matching_keys(candidates: &str, target: &Target) -> Result<String> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path};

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
