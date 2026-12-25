//! Certificate identities: validation, key and CSR creation, verification.
use crate::tool::tool;
use anyhow::{bail, Result};
use rsk_core::{capture, path_str, set_mode};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub fn verify(cert: &Path, ca: &Path, purpose: &str, crl: Option<&Path>) -> Result<bool> {
    if !["sslclient", "sslserver"].contains(&purpose) {
        bail!("Invalid certificate purpose");
    }
    let mut cmd = Command::new("openssl");
    cmd.args(["verify", "-CAfile"])
        .arg(ca)
        .args(["-purpose", purpose]);
    if let Some(v) = crl {
        cmd.arg("-CRLfile").arg(v).arg("-crl_check");
    }
    Ok(cmd
        .arg(cert)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?
        .success())
}
pub fn valid_identity(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}
pub fn create_csr(root: &Path, identity: &str, algorithm: &str) -> Result<PathBuf> {
    if !valid_identity(identity) {
        bail!("Invalid certificate identity");
    }
    fs::create_dir_all(root)?;
    set_mode(root, 0o700)?;
    let key = root.join(format!("{identity}.key"));
    let csr = root.join(format!("{identity}.csr"));
    if key.exists() || csr.exists() {
        bail!("Identity exists, refusing overwrite");
    }
    let mut cmd = Command::new("openssl");
    cmd.arg("genpkey");
    match algorithm {
        "RSA2048" => {
            cmd.args(["-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048"]);
        }
        "RSA4096" => {
            cmd.args(["-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:4096"]);
        }
        "ECCP256" => {
            cmd.args(["-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-256"]);
        }
        "ECCP384" => {
            cmd.args(["-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-384"]);
        }
        _ => bail!("Unsupported key algorithm"),
    }
    capture(cmd.arg("-out").arg(&key))?.ensure("key generation")?;
    set_mode(&key, 0o600)?;
    tool(
        "openssl",
        &[
            "req",
            "-new",
            "-key",
            path_str(&key)?,
            "-subj",
            &format!("/CN={identity}"),
            "-out",
            path_str(&csr)?,
        ],
    )?;
    Ok(csr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_identity_cannot_add_certificate_fields_with_a_newline() {
        assert!(valid_identity("camera-01"));
        assert!(!valid_identity("a\nCN=evil"));
    }
}
