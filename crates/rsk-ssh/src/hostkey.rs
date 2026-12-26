//! The out-of-band host key pin: what counts as the expected server.
use crate::openssh::openssh;
use anyhow::{bail, Result};
use rsk_core::{capture_deadline, Target};
use std::{path::Path, time::Duration};

/// True only when the file holds at least one key and every key has the expected fingerprint.
pub(crate) fn pinned(known_hosts: &Path, fingerprint: &str, limit: Duration) -> Result<bool> {
    let listed = capture_deadline(
        openssh("ssh-keygen")?
            .args(["-E", "sha256", "-lf"])
            .arg(known_hosts),
        b"",
        limit,
    )?
    .ensure("check host pin")?;
    let mut pins = listed
        .stdout
        .lines()
        .filter_map(|l| l.split_whitespace().nth(1))
        .peekable();
    Ok(pins.peek().is_some() && pins.all(|p| p == fingerprint))
}
/// The SHA256 fingerprint of one known_hosts line; none when ssh-keygen cannot read it.
pub(crate) fn fingerprint_of(line: &str, limit: Duration) -> Result<Option<String>> {
    // ssh-keygen reads the candidate from stdin.
    let listed = capture_deadline(
        openssh("ssh-keygen")?.args(["-E", "sha256", "-lf", "-"]),
        format!("{line}\n").as_bytes(),
        limit,
    )?;
    Ok(listed
        .stdout
        .split_whitespace()
        .nth(1)
        .filter(|_| listed.exit_code == 0)
        .map(str::to_string))
}
/// Keep only the offered keys that match the out-of-band fingerprint, as known_hosts lines.
pub(crate) fn matching_keys(candidates: &str, target: &Target, limit: Duration) -> Result<String> {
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
        // The host field is reconstructed here.
        if fingerprint_of(line, limit)?.as_deref() == Some(target.fingerprint.as_str()) {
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
pub(crate) mod tests {
    use super::*;
    use rsk_core::capture;
    const AMPLE: Duration = Duration::from_secs(60);
    use rsk_core::testing::TempDir;
    use std::{fs, path::Path};

    /// Throwaway key: (scanned-style line, fingerprint).
    pub(crate) fn key(dir: &Path, name: &str) -> (String, String) {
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
    /// Two throwaway keys and a target pinned to the given one.
    fn two_keys(dir: &Path) -> [(String, String); 2] {
        [key(dir, "a"), key(dir, "b")]
    }
    fn pinned_to(fingerprint: &str) -> Target {
        Target {
            host: "h".into(),
            fingerprint: fingerprint.into(),
            ..rsk_core::testing::target()
        }
    }

    #[test]
    fn only_the_offered_key_that_matches_the_pin_is_kept() {
        let temp = TempDir::new().unwrap();
        let [(good, good_fp), (other, _)] = two_keys(temp.path());
        assert_eq!(
            matching_keys(&good, &pinned_to(&good_fp), AMPLE).unwrap(),
            good
        );
        let both = format!("# banner\n{other}{good}");
        assert_eq!(
            matching_keys(&both, &pinned_to(&good_fp), AMPLE).unwrap(),
            good
        );
    }
    #[test]
    fn a_wrong_pin_or_an_empty_scan_is_refused() {
        let temp = TempDir::new().unwrap();
        let [(good, good_fp), (_, other_fp)] = two_keys(temp.path());
        assert!(matching_keys(&good, &pinned_to(&other_fp), AMPLE).is_err());
        assert!(matching_keys("", &pinned_to(&good_fp), AMPLE).is_err());
        assert!(matching_keys("# no keys\n", &pinned_to(&good_fp), AMPLE).is_err());
    }
    #[test]
    fn a_replaced_or_extended_known_hosts_is_refused() {
        let temp = TempDir::new().unwrap();
        let [(good, good_fp), (other, _)] = two_keys(temp.path());
        let known = temp.path().join("known_hosts");
        fs::write(&known, &good).unwrap();
        assert!(pinned(&known, &good_fp, AMPLE).unwrap());
        for tampered in [other.clone(), format!("{good}{other}")] {
            fs::write(&known, tampered).unwrap();
            assert!(!pinned(&known, &good_fp, AMPLE).unwrap());
        }
    }
    #[test]
    fn the_stored_line_names_the_enrolled_host_and_port() {
        let temp = TempDir::new().unwrap();
        let (line, fingerprint) = key(temp.path(), "a");
        let scanned = line.replacen("h ", "somewhere-else ", 1);
        let target = Target {
            host: "192.0.2.7".into(),
            port: 2222,
            fingerprint,
            ..rsk_core::testing::target()
        };
        assert_eq!(
            matching_keys(&scanned, &target, AMPLE).unwrap(),
            line.replacen("h ", "[192.0.2.7]:2222 ", 1)
        );
    }
}
