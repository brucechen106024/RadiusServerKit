//! The CA, server and lab client certificates used by FreeRADIUS.
use crate::tool::tool;
use anyhow::{bail, Result};
use rsk_core::{path_str, set_mode};
use std::{fs, path::Path};

pub fn generate(root: &Path, lab: bool) -> Result<()> {
    fs::create_dir_all(root)?;
    set_mode(root, 0o750)?;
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
        fs::write(&ext,format!("basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage={eku}\n{}",if name=="server"{"subjectAltName=DNS:radiusserverkit\n"}else{""}))?;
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
