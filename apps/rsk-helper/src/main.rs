use anyhow::{bail, Result};
use rsk_core::Status;
use std::{path::Path, process::ExitCode};
fn main() -> ExitCode {
    match run() {
        Ok(n) => ExitCode::from(n),
        Err(e) => {
            eprintln!("{e:#}");
            ExitCode::from(1)
        }
    }
}
fn run() -> Result<u8> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let action = args.first().map(String::as_str).unwrap_or("");
    match action {
        "init" => {
            let conf = Path::new("/etc/radiusserverkit");
            let pki = conf.join("pki");
            let radius = conf.join("raddb");
            if args.len() != 1 {
                bail!("No arguments accepted for init");
            }
            rsk_pki::generate(&pki, false)?;
            if !radius.exists() {
                rsk_pki::make_radius_config(&radius, &pki, None)?;
            }
            Ok(0)
        }
        "lab-preflight" => {
            println!(
                "{}",
                serde_json::to_string_pretty(&rsk_lab::capabilities())?
            );
            Ok(0)
        }
        "lab-direct" | "lab-wired" | "lab-wired-keep" | "lab-wireless" => {
            if args.len() != 1 {
                bail!("Unexpected extra arguments");
            }
            let mode = if action == "lab-direct" {
                "direct"
            } else if action == "lab-wireless" {
                "wireless"
            } else {
                "wired"
            };
            let r = rsk_lab::run(mode, action == "lab-wired-keep")?;
            println!("{}", serde_json::to_string_pretty(&r)?);
            Ok(if r.status == Status::Pass { 0 } else { 2 })
        }
        "pki-init-ca" => {
            if args.len() != 3 {
                bail!("pki-init-ca <workspace> <CA-name>");
            }
            rsk_pki::init_ca(Path::new(&args[1]), &args[2])?;
            Ok(0)
        }
        "pki-sign" => {
            if !(args.len() == 5 || args.len() == 6) {
                bail!("pki-sign <workspace> <identity> <csr> <client|server> [dns]");
            }
            let path = rsk_pki::sign_csr(
                Path::new(&args[1]),
                &args[2],
                Path::new(&args[3]),
                &args[4],
                args.get(5).map(String::as_str),
            )?;
            println!("{}", path.display());
            Ok(0)
        }
        "pki-crl" => {
            if args.len() != 2 {
                bail!("pki-crl <workspace>");
            }
            rsk_pki::generate_crl(Path::new(&args[1]))?;
            Ok(0)
        }
        "pki-revoke" => {
            if args.len() != 3 {
                bail!("pki-revoke <workspace> <identity>");
            }
            rsk_pki::revoke(Path::new(&args[1]), &args[2])?;
            Ok(0)
        }
        "pki-csr" => {
            if args.len() != 4 {
                bail!("pki-csr <workspace> <identity> <RSA2048|RSA4096|ECCP256|ECCP384>");
            }
            // Standalone helper subcommand invoked directly by an authorized local administrator, not from server web API.
            let path = rsk_pki::create_csr(Path::new(&args[1]), &args[2], &args[3])?;
            println!("{}", path.display());
            Ok(0)
        }
        "pki-verify" => {
            if !(args.len() == 4 || args.len() == 5) {
                bail!("pki-verify <cert> <ca> <sslclient|sslserver> [crl]");
            }
            let good = rsk_pki::verify(
                Path::new(&args[1]),
                Path::new(&args[2]),
                &args[3],
                args.get(4).map(Path::new),
            )?;
            println!("{}", if good { "PASS" } else { "FAIL" });
            Ok(if good { 0 } else { 1 })
        }
        _ => bail!("Unknown helper action"),
    }
}
