//! The CA, server and lab client certificates used by FreeRADIUS.
use crate::tool::{leaf_extensions, tool};
use anyhow::{bail, Result};
use rsk_core::{path_str, set_mode};
use std::{fs, path::Path};

/// True when a complete PKI is already there, false when the directory holds none. Anything in
/// between is refused: without this, certificates whose CA key was lost would be overwritten.
fn existing(root: &Path, lab: bool) -> Result<bool> {
    const SERVER: [&str; 3] = ["ca.pem", "server.pem", "server.key"];
    const CLIENT: [&str; 2] = ["client.pem", "client.key"];
    let present = |name: &&str| root.join(name).is_file();
    let has_key = present(&"ca.key");
    let complete = SERVER.iter().all(present) && (!lab || CLIENT.iter().all(present));
    if has_key && complete {
        return Ok(true);
    }
    if has_key || SERVER.iter().chain(&CLIENT).any(|f| root.join(f).exists()) {
        bail!("Partial PKI exists; review manually");
    }
    Ok(false)
}
pub fn generate(root: &Path, lab: bool) -> Result<()> {
    fs::create_dir_all(root)?;
    set_mode(root, 0o750)?;
    if existing(root, lab)? {
        return Ok(());
    }
    let ca = root.join("ca.key");
    let cap = root.join("ca.pem");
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
            path_str(&ca)?,
            "-out",
            path_str(&cap)?,
        ],
    )?;
    set_mode(&ca, 0o600)?;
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
                path_str(&key)?,
                "-out",
                path_str(&csr)?,
            ],
        )?;
        set_mode(&key, 0o600)?;
        let san = (name == "server").then_some("radiusserverkit");
        fs::write(&ext, leaf_extensions(eku, san))?;
        tool(
            "openssl",
            &[
                "x509",
                "-req",
                "-in",
                path_str(&csr)?,
                "-CA",
                path_str(&cap)?,
                "-CAkey",
                path_str(&ca)?,
                "-CAcreateserial",
                "-days",
                "365",
                "-sha256",
                "-extfile",
                path_str(&ext)?,
                "-out",
                path_str(&cert)?,
            ],
        )?;
        fs::remove_file(ext)?;
    }
    // CA private key remains root-only. Only server key/certificate and CA public cert are exposed to freerad.
    tool("chown", &["root:freerad", path_str(root)?])?;
    for name in ["ca.pem", "server.pem", "server.key"] {
        let f = root.join(name);
        tool("chown", &["root:freerad", path_str(&f)?])?;
        set_mode(&f, 0o640)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsk_core::testing::TempDir;

    fn with(files: &[&str]) -> TempDir {
        let dir = TempDir::new().unwrap();
        for name in files {
            fs::write(dir.path().join(name), "kept").unwrap();
        }
        dir
    }
    #[test]
    fn a_complete_pki_is_kept_and_an_empty_directory_is_new() {
        let complete = with(&["ca.key", "ca.pem", "server.pem", "server.key"]);
        assert!(existing(complete.path(), false).unwrap());
        assert!(
            existing(complete.path(), true).is_err(),
            "lab also needs client files"
        );
        assert!(!existing(with(&[]).path(), false).unwrap());
    }
    #[test]
    fn certificates_without_their_ca_key_are_never_overwritten() {
        for leftover in [
            "ca.pem",
            "server.pem",
            "server.key",
            "client.pem",
            "client.key",
        ] {
            let dir = with(&[leftover]);
            assert!(generate(dir.path(), false).is_err(), "{leftover}");
            assert_eq!(
                fs::read_to_string(dir.path().join(leftover)).unwrap(),
                "kept"
            );
        }
    }
}
