//! Standalone CA: workspace, CSR signing, revocation and CRL.
use crate::{
    tool::{leaf_extensions, tool},
    valid_identity,
};
use anyhow::{bail, Context, Result};
use rsk_core::{capture, path_str, random_hex, set_mode};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Standalone CA workspace for operator-reviewed CSR issuance. Not linked to live RADIUS.
pub fn init_ca(root: &Path, cn: &str) -> Result<()> {
    if !valid_identity(cn) || root.exists() {
        bail!("Invalid CA name or existing workspace");
    }
    fs::create_dir_all(root)?;
    set_mode(root, 0o700)?;
    let root = fs::canonicalize(root)?;
    let path = path_str(&root)?;
    if path.contains('$') || path.contains('"') || path.contains('\n') || path.contains('\r') {
        bail!("Unsupported CA path")
    }
    for d in ["private", "issued", "newcerts"] {
        fs::create_dir(root.join(d))?;
        set_mode(&root.join(d), 0o700)?;
    }
    for (name, value) in [
        ("index.txt", ""),
        ("serial", "1000\n"),
        ("crlnumber", "1000\n"),
    ] {
        fs::write(root.join(name), value)?;
    }
    tool(
        "openssl",
        &[
            "req",
            "-x509",
            "-newkey",
            "rsa:3072",
            "-nodes",
            "-sha256",
            "-days",
            "3650",
            "-subj",
            &format!("/CN={cn}"),
            "-addext",
            "basicConstraints=critical,CA:TRUE",
            "-addext",
            "keyUsage=critical,keyCertSign,cRLSign",
            "-keyout",
            path_str(&root.join("private/ca.key"))?,
            "-out",
            path_str(&root.join("ca.pem"))?,
        ],
    )?;
    set_mode(&root.join("private/ca.key"), 0o600)?;
    fs::write(
        root.join("openssl.cnf"),
        format!(
            r#"[ ca ]
default_ca = CA_default
[ CA_default ]
dir = "{path}"
database = $dir/index.txt
new_certs_dir = $dir/newcerts
certificate = $dir/ca.pem
private_key = $dir/private/ca.key
serial = $dir/serial
crlnumber = $dir/crlnumber
default_md = sha256
default_days = 365
default_crl_days = 7
policy = policy_basic
unique_subject = no
copy_extensions = none
[ policy_basic ]
commonName = supplied
"#
        ),
    )?;
    Ok(())
}
/// Caller must serialize CA operations; lock file is fail-closed after abnormal interruption.
struct CaLock(PathBuf);
impl CaLock {
    fn acquire(root: &Path) -> Result<Self> {
        let p = root.join(".operation-lock");
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&p)
            .context("CA busy or lock requires operator review")?;
        Ok(Self(p))
    }
}
impl Drop for CaLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
pub fn sign_csr(
    root: &Path,
    identity: &str,
    csr: &Path,
    role: &str,
    dns: Option<&str>,
) -> Result<PathBuf> {
    if !valid_identity(identity) || !["client", "server"].contains(&role) {
        bail!("Invalid identity or role");
    }
    if role == "server"
        && !dns
            .map(|d| {
                !d.is_empty()
                    && d.len() <= 253
                    && d.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
            })
            .unwrap_or(false)
    {
        bail!("Server DNS name required");
    }
    let _lock = CaLock::acquire(root)?;
    let subject = capture(Command::new("openssl").args(["req", "-in"]).arg(csr).args([
        "-verify",
        "-noout",
        "-subject",
        "-nameopt",
        "sep_multiline,sname,space_eq",
    ]))?
    .ensure("CSR signature")?;
    check_common_name(&subject.stdout, identity)?;
    let cert = root.join("issued").join(format!("{identity}.pem"));
    if cert.exists() {
        bail!("Certificate exists");
    }
    let ext = root.join(format!("issue-{}.ext", random_hex(8)));
    let server = role == "server";
    let eku = if server { "serverAuth" } else { "clientAuth" };
    fs::write(&ext, leaf_extensions(eku, dns.filter(|_| server)))?;
    let result = tool(
        "openssl",
        &[
            "ca",
            "-batch",
            "-config",
            path_str(&root.join("openssl.cnf"))?,
            "-in",
            path_str(csr)?,
            "-out",
            path_str(&cert)?,
            "-extfile",
            path_str(&ext)?,
        ],
    );
    let _ = fs::remove_file(ext);
    result?;
    Ok(cert)
}
/// Restricts issuance to one explicitly approved exact CN.
fn check_common_name(subject: &str, identity: &str) -> Result<()> {
    let names: Vec<_> = subject
        .lines()
        .filter_map(|line| line.trim().strip_prefix("CN = "))
        .collect();
    if names != [identity] {
        bail!("CSR commonName does not match approved identity");
    }
    Ok(())
}
pub fn generate_crl(root: &Path) -> Result<()> {
    let _lock = CaLock::acquire(root)?;
    write_crl(root)
}
fn write_crl(root: &Path) -> Result<()> {
    tool(
        "openssl",
        &[
            "ca",
            "-config",
            path_str(&root.join("openssl.cnf"))?,
            "-gencrl",
            "-out",
            path_str(&root.join("ca.crl.pem"))?,
        ],
    )
}
pub fn revoke(root: &Path, identity: &str) -> Result<()> {
    if !valid_identity(identity) {
        bail!("Invalid identity");
    }
    let _lock = CaLock::acquire(root)?;
    tool(
        "openssl",
        &[
            "ca",
            "-config",
            path_str(&root.join("openssl.cnf"))?,
            "-revoke",
            path_str(&root.join("issued").join(format!("{identity}.pem")))?,
        ],
    )?;
    write_crl(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsk_core::testing::TempDir;

    #[test]
    fn only_one_operation_holds_the_ca() {
        let dir = TempDir::new().unwrap();
        let held = CaLock::acquire(dir.path()).unwrap();
        for result in [generate_crl(dir.path()), revoke(dir.path(), "camera01")] {
            assert!(result.unwrap_err().to_string().contains("CA busy"));
        }
        drop(held);
        CaLock::acquire(dir.path()).unwrap();
    }
    #[test]
    fn bad_requests_are_refused_before_anything_is_written() {
        let dir = TempDir::new().unwrap();
        let csr = dir.path().join("x.csr");
        // The reason matters: a later openssl failure would also be an error.
        let refusal = |result: Result<PathBuf>| result.unwrap_err().to_string();
        for (identity, role, dns, reason) in [
            ("a/b", "client", None, "Invalid identity or role"),
            ("ok", "admin", None, "Invalid identity or role"),
            ("ok", "server", None, "Server DNS name required"),
            ("ok", "server", Some("bad name"), "Server DNS name required"),
        ] {
            let got = refusal(sign_csr(dir.path(), identity, &csr, role, dns));
            assert_eq!(got, reason, "{identity} {role}");
        }
        let got = revoke(dir.path(), "../x").unwrap_err().to_string();
        assert_eq!(got, "Invalid identity");
        assert!(
            init_ca(dir.path(), "Test-CA").is_err(),
            "existing workspace"
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
    #[test]
    fn a_csr_must_name_exactly_the_approved_identity() {
        assert!(check_common_name("subject=\n    CN = camera01\n", "camera01").is_ok());
        for subject in [
            "",
            "    CN = other\n",
            "    CN = camera01\n    CN = camera01\n",
            "    CN = camera01x\n",
        ] {
            assert!(check_common_name(subject, "camera01").is_err(), "{subject}");
        }
    }
}
