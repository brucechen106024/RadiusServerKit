//! A private FreeRADIUS configuration derived from the distribution default.
use crate::tool::tool;
use anyhow::{bail, Context, Result};
use rsk_core::{path_str, random_hex, set_mode};
use std::{fs, path::Path};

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
/// Adjust the distribution's radiusd.conf. Proxying is switched off: it is not used, and
/// it opens UDP sockets on every interface. A lab also keeps its runtime files to itself.
fn server_config(config: &str, runtime: Option<&Path>) -> String {
    let mut lines: Vec<String> = config
        .lines()
        .map(|line| {
            let key = line.split('=').next().unwrap_or("").trim();
            match runtime {
                Some(dir) if ["logdir", "run_dir", "radacctdir"].contains(&key) => {
                    format!("{key} = {}", dir.display())
                }
                _ => line.to_string(),
            }
        })
        .collect();
    let off = "proxy_requests = no";
    let mut found = false;
    for line in &mut lines {
        if line.split('=').next().unwrap_or("").trim() == "proxy_requests" {
            *line = off.into();
            found = true;
        }
    }
    if !found {
        lines.push(off.into());
    }
    lines.join("\n") + "\n"
}
/// Rewrites a copy of the distribution configuration; returns the client secret and, for a lab,
/// the directory its daemon keeps its runtime files in.
fn configure(
    dest: &Path,
    pki: &Path,
    lab_password: Option<&str>,
) -> Result<(String, Option<std::path::PathBuf>)> {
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
        path_str(pki)?
    );
    rewrite_regular(&dest.join("mods-available/eap"), |_| eap)?;
    rewrite_regular(
        &dest.join("mods-config/files/authorize"),
        |_| match lab_password {
            Some(p) => format!("lab-user Cleartext-Password := \"{p}\"\n"),
            None => "# No default production password accounts.\n".into(),
        },
    )?;
    let runtime = match lab_password {
        Some(_) => Some(dest.parent().context("lab root")?.join("runtime")),
        None => None,
    };
    rewrite_regular(&dest.join("radiusd.conf"), |s| {
        server_config(&s, runtime.as_deref())
    })?;
    Ok((secret, runtime))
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
    tool("cp", &["-a", "/etc/freeradius/3.0/.", path_str(dest)?])?;
    fix_links(dest, source, dest)?;
    let (secret, runtime) = configure(dest, pki, lab_password)?;
    if let Some(runtime) = &runtime {
        fs::create_dir_all(runtime)?;
        tool("chown", &["freerad:freerad", path_str(runtime)?])?;
        set_mode(runtime, 0o770)?;
    }
    tool("chown", &["-R", "root:freerad", path_str(dest)?])?;
    tool("chmod", &["-R", "u=rwX,g=rX,o=", path_str(dest)?])?;
    Ok(secret)
}

#[cfg(test)]
mod tests {
    use super::{configure, loopback_only, server_config};
    use std::path::Path;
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
    #[test]
    fn proxying_is_switched_off_so_no_wildcard_proxy_sockets_open() {
        let stock = "proxy_requests  = yes\n#proxy_requests = yes\nlogdir = /var/log\n";
        let server = server_config(stock, None);
        assert_eq!(
            server,
            "proxy_requests = no\n#proxy_requests = yes\nlogdir = /var/log\n"
        );
    }
    #[test]
    fn a_lab_server_keeps_its_runtime_files_in_the_lab_directory() {
        let lab = server_config(
            "logdir = /var/log\nrun_dir = /run\n",
            Some(Path::new("/lab")),
        );
        assert!(lab.starts_with("logdir = /lab\nrun_dir = /lab\n"), "{lab}");
    }
    #[test]
    fn a_configuration_without_the_proxy_setting_gets_it() {
        assert!(server_config("logdir = /var/log\n", None).contains("\nproxy_requests = no\n"));
    }
    #[test]
    fn a_production_configuration_is_written_without_proxying() {
        let dir = rsk_core::testing::TempDir::new().unwrap();
        let dest = dir.path();
        for name in ["mods-available", "mods-config/files", "sites-available"] {
            std::fs::create_dir_all(dest.join(name)).unwrap();
        }
        for (name, text) in [
            ("radiusd.conf", "proxy_requests = yes\n"),
            ("mods-available/eap", ""),
            ("mods-config/files/authorize", ""),
        ] {
            std::fs::write(dest.join(name), text).unwrap();
        }
        configure(dest, dest, None).unwrap();
        let written = std::fs::read_to_string(dest.join("radiusd.conf")).unwrap();
        assert_eq!(written, "proxy_requests = no\n");
    }
}
