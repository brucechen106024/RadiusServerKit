//! OpenSSL-backed certificate operations; no custom cryptography.
use anyhow::{bail, Context, Result};
use rsk_core::{capture, random_hex};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
fn tool(program: &str, args: &[&str]) -> Result<()> {
    capture(Command::new(program).args(args))?.ensure(program)?;
    Ok(())
}
fn p(p: &Path) -> Result<&str> {
    p.to_str().context("Non UTF-8 path")
}
#[cfg(unix)]
fn mode(path: &Path, value: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(value))?;
    Ok(())
}
#[cfg(not(unix))]
fn mode(_: &Path, _: u32) -> Result<()> {
    Ok(())
}
pub fn generate(root: &Path, lab: bool) -> Result<()> {
    fs::create_dir_all(root)?;
    mode(root, 0o750)?;
    let ca = root.join("ca.key");
    let cap = root.join("ca.pem");
    if ca.exists() {
        let names = if lab {
            vec![
                "ca.pem",
                "server.pem",
                "server.key",
                "client.pem",
                "client.key",
            ]
        } else {
            vec!["ca.pem", "server.pem", "server.key"]
        };
        if names.iter().any(|f| !root.join(f).is_file()) {
            bail!("Partial PKI exists; review manually");
        }
        return Ok(());
    }
    tool(
        "openssl",
        &[
            "req",
            "-x509",
            "-newkey",
            "rsa:3072",
            "-nodes",
            "-days",
            "3650",
            "-subj",
            "/CN=RadiusServerKit Dedicated CA",
            "-addext",
            "basicConstraints=critical,CA:TRUE",
            "-addext",
            "keyUsage=critical,keyCertSign,cRLSign",
            "-keyout",
            p(&ca)?,
            "-out",
            p(&cap)?,
        ],
    )?;
    mode(&ca, 0o600)?;
    let roles = if lab {
        vec![
            ("server", "serverAuth", "radiusserverkit"),
            ("client", "clientAuth", "lab-client"),
        ]
    } else {
        vec![("server", "serverAuth", "radiusserverkit")]
    };
    for (name, eku, cn) in roles {
        let key = root.join(format!("{name}.key"));
        let csr = root.join(format!("{name}.csr"));
        let cert = root.join(format!("{name}.pem"));
        let ext = root.join(format!("{name}.ext"));
        tool(
            "openssl",
            &[
                "req",
                "-new",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-subj",
                &format!("/CN={cn}"),
                "-keyout",
                p(&key)?,
                "-out",
                p(&csr)?,
            ],
        )?;
        mode(&key, 0o600)?;
        fs::write(&ext,format!("basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage={eku}\n{}",if name=="server"{"subjectAltName=DNS:radiusserverkit\n"}else{""}))?;
        tool(
            "openssl",
            &[
                "x509",
                "-req",
                "-in",
                p(&csr)?,
                "-CA",
                p(&cap)?,
                "-CAkey",
                p(&ca)?,
                "-CAcreateserial",
                "-days",
                "365",
                "-sha256",
                "-extfile",
                p(&ext)?,
                "-out",
                p(&cert)?,
            ],
        )?;
        fs::remove_file(ext)?;
    }
    // CA private key remains root-only. Only server key/certificate and CA public cert are exposed to freerad.
    tool("chown", &["root:freerad", p(root)?])?;
    for name in ["ca.pem", "server.pem", "server.key"] {
        let f = root.join(name);
        tool("chown", &["root:freerad", p(&f)?])?;
        mode(&f, 0o640)?;
    }
    Ok(())
}
fn rewrite_regular(file: &Path, transform: impl FnOnce(String) -> String) -> Result<()> {
    if fs::symlink_metadata(file)?.file_type().is_symlink() {
        bail!("Unexpected symlink: {}", file.display());
    }
    let old = fs::read_to_string(file)?;
    fs::write(file, transform(old))?;
    Ok(())
}
#[cfg(unix)]
fn fix_links(root: &Path, source: &Path, dir: &Path) -> Result<()> {
    use std::os::unix::fs::symlink;
    for item in fs::read_dir(dir)? {
        let path = item?.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            let link = fs::read_link(&path)?;
            if link.is_absolute() {
                if let Ok(rel) = link.strip_prefix(source) {
                    let target = root.join(rel);
                    fs::remove_file(&path)?;
                    symlink(target, &path)?;
                }
            }
        } else if meta.is_dir() {
            fix_links(root, source, &path)?;
        }
    }
    Ok(())
}
#[cfg(not(unix))]
fn fix_links(_: &Path, _: &Path, _: &Path) -> Result<()> {
    bail!("Linux only")
}
/// Rewrite a wildcard listen address to loopback. Distro defaults may carry a trailing comment.
fn loopback_only(line: &str) -> String {
    match line.split('#').next().unwrap_or("").trim() {
        "ipaddr = *" => "    ipaddr = 127.0.0.1".into(),
        "ipv6addr = ::" => "    ipv6addr = ::1".into(),
        _ => line.to_string(),
    }
}
pub fn make_radius_config(dest: &Path, pki: &Path, lab_password: Option<&str>) -> Result<String> {
    if let Some(password) = lab_password {
        if password.is_empty() || !password.bytes().all(|b| b.is_ascii_hexdigit()) {
            bail!("Invalid isolated lab password");
        }
    }
    let source = Path::new("/etc/freeradius/3.0");
    if dest.exists() {
        bail!("Refusing overwrite: {}", dest.display());
    }
    fs::create_dir_all(dest)?;
    tool("cp", &["-a", "/etc/freeradius/3.0/.", p(dest)?])?;
    fix_links(dest, source, dest)?;
    let secret = random_hex(32);
    fs::write(dest.join("clients.conf"),format!("client rsk_loopback {{\n ipaddr = 127.0.0.1\n secret = {secret}\n require_message_authenticator = yes\n}}\n"))?;
    for filename in ["default", "inner-tunnel"] {
        let path = dest.join("sites-available").join(filename);
        if path.exists() {
            rewrite_regular(&path, |s| {
                s.lines().map(loopback_only).collect::<Vec<_>>().join("\n") + "\n"
            })?;
        }
    }
    let eap = format!(
        r#"eap {{
 default_eap_type = tls
 timer_expire = 60
 ignore_unknown_eap_types = no
 tls-config tls-common {{
  private_key_file = "{0}/server.key"
  certificate_file = "{0}/server.pem"
  ca_file = "{0}/ca.pem"
  tls_min_version = "1.2"
 }}
 tls {{ tls = tls-common }}
 ttls {{
  tls = tls-common
  default_eap_type = mschapv2
  virtual_server = "inner-tunnel"
 }}
 peap {{
  tls = tls-common
  default_eap_type = mschapv2
  virtual_server = "inner-tunnel"
 }}
 mschapv2 {{ }}
}}"#,
        p(pki)?
    );
    rewrite_regular(&dest.join("mods-available/eap"), |_| eap)?;
    rewrite_regular(
        &dest.join("mods-config/files/authorize"),
        |_| match lab_password {
            Some(p) => format!("lab-user Cleartext-Password := \"{p}\"\n"),
            None => "# No default production password accounts.\n".into(),
        },
    )?;
    if lab_password.is_some() {
        let runtime = dest.parent().context("lab root")?.join("runtime");
        fs::create_dir_all(&runtime)?;
        rewrite_regular(&dest.join("radiusd.conf"), |s| {
            s.lines()
                .map(|line| {
                    let key = line.split('=').next().unwrap_or("").trim();
                    if ["logdir", "run_dir", "radacctdir"].contains(&key) {
                        format!("{key} = {}", runtime.display())
                    } else {
                        line.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
                + "\n"
        })?;
        tool("chown", &["freerad:freerad", p(&runtime)?])?;
        mode(&runtime, 0o770)?;
    }
    tool("chown", &["-R", "root:freerad", p(dest)?])?;
    tool("chmod", &["-R", "u=rwX,g=rX,o=", p(dest)?])?;
    Ok(secret)
}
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
    mode(root, 0o700)?;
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
    mode(&key, 0o600)?;
    tool(
        "openssl",
        &[
            "req",
            "-new",
            "-key",
            p(&key)?,
            "-subj",
            &format!("/CN={identity}"),
            "-out",
            p(&csr)?,
        ],
    )?;
    Ok(csr)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity() {
        assert!(valid_identity("camera-01"));
        assert!(!valid_identity("a\nCN=evil"));
    }
}
/// Standalone CA workspace for operator-reviewed CSR issuance. Not linked to live RADIUS.
pub fn init_ca(root: &Path, cn: &str) -> Result<()> {
    if !valid_identity(cn) || root.exists() {
        bail!("Invalid CA name or existing workspace");
    }
    fs::create_dir_all(root)?;
    mode(root, 0o700)?;
    let root = fs::canonicalize(root)?;
    let path = p(&root)?;
    if path.contains('$') || path.contains('"') || path.contains('\n') || path.contains('\r') {
        bail!("Unsupported CA path")
    }
    for d in ["private", "issued", "newcerts"] {
        fs::create_dir(root.join(d))?;
        mode(&root.join(d), 0o700)?;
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
            p(&root.join("private/ca.key"))?,
            "-out",
            p(&root.join("ca.pem"))?,
        ],
    )?;
    mode(&root.join("private/ca.key"), 0o600)?;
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
    // Restrict issuance to one explicitly approved exact CN; do not copy requester extensions.
    let cns: Vec<_> = subject
        .stdout
        .lines()
        .filter_map(|line| line.trim().strip_prefix("CN = "))
        .collect();
    if cns.len() != 1 || cns[0] != identity {
        bail!("CSR commonName does not match approved identity");
    }
    let cert = root.join("issued").join(format!("{identity}.pem"));
    if cert.exists() {
        bail!("Certificate exists");
    }
    let ext = root.join(format!("issue-{}.ext", random_hex(8)));
    fs::write(&ext,format!("basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage={}\n{}",if role=="server"{"serverAuth"}else{"clientAuth"},dns.map(|d|format!("subjectAltName=DNS:{d}\n")).filter(|_|role=="server").unwrap_or_default()))?;
    let result = tool(
        "openssl",
        &[
            "ca",
            "-batch",
            "-config",
            p(&root.join("openssl.cnf"))?,
            "-in",
            p(csr)?,
            "-out",
            p(&cert)?,
            "-extfile",
            p(&ext)?,
        ],
    );
    let _ = fs::remove_file(ext);
    result?;
    Ok(cert)
}
pub fn generate_crl(root: &Path) -> Result<()> {
    let _lock = CaLock::acquire(root)?;
    tool(
        "openssl",
        &[
            "ca",
            "-config",
            p(&root.join("openssl.cnf"))?,
            "-gencrl",
            "-out",
            p(&root.join("ca.crl.pem"))?,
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
            p(&root.join("openssl.cnf"))?,
            "-revoke",
            p(&root.join("issued").join(format!("{identity}.pem")))?,
        ],
    )?;
    tool(
        "openssl",
        &[
            "ca",
            "-config",
            p(&root.join("openssl.cnf"))?,
            "-gencrl",
            "-out",
            p(&root.join("ca.crl.pem"))?,
        ],
    )
}
#[cfg(test)]
mod listen_tests {
    use super::loopback_only;
    #[test]
    fn wildcard_listeners_become_loopback() {
        assert_eq!(
            loopback_only("\tipv6addr = ::\t# any.  ::1 == localhost").trim(),
            "ipv6addr = ::1"
        );
        assert_eq!(loopback_only("\tipv6addr = ::").trim(), "ipv6addr = ::1");
        assert_eq!(loopback_only("\tipaddr = *").trim(), "ipaddr = 127.0.0.1");
        assert_eq!(loopback_only("#\tipv6addr = ::"), "#\tipv6addr = ::");
        assert_eq!(loopback_only("\tipv6addr = ::1"), "\tipv6addr = ::1");
    }
}
