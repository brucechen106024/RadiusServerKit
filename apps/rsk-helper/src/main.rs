// Its socket is Linux only, so elsewhere only the tests use it.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod admin;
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
    check_arguments(&args)?;
    match action {
        "admin-serve" => {
            admin_serve()?;
            Ok(0)
        }
        "init" => {
            let conf = Path::new("/etc/radiusserverkit");
            let pki = conf.join("pki");
            let radius = conf.join("raddb");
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
            // 2: blocked, as for a lab that cannot run.
            Ok(if rsk_lab::ready() { 0 } else { 2 })
        }
        "lab-direct" | "lab-wired" | "lab-wired-keep" | "lab-wireless" => {
            let (mode, keep) = lab_mode(action);
            let r = rsk_lab::run(mode, keep)?;
            println!("{}", serde_json::to_string_pretty(&r)?);
            Ok(if r.status == Status::Pass { 0 } else { 2 })
        }
        "pki-init-ca" => {
            rsk_pki::init_ca(Path::new(&args[1]), &args[2])?;
            Ok(0)
        }
        "pki-sign" => {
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
            rsk_pki::generate_crl(Path::new(&args[1]))?;
            Ok(0)
        }
        "pki-revoke" => {
            rsk_pki::revoke(Path::new(&args[1]), &args[2])?;
            Ok(0)
        }
        "pki-csr" => {
            // Standalone helper subcommand invoked directly by an authorized local administrator, not from server web API.
            let path = rsk_pki::create_csr(Path::new(&args[1]), &args[2], &args[3])?;
            println!("{}", path.display());
            Ok(0)
        }
        "pki-verify" => {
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
/// Which actions exist and how many arguments (the action included) each one takes.
fn check_arguments(args: &[String]) -> Result<()> {
    let (accepted, usage): (&[usize], &str) = match args.first().map(String::as_str) {
        Some("lab-preflight") => return Ok(()),
        Some("init" | "admin-serve") => (&[1], "No arguments accepted"),
        Some("lab-direct" | "lab-wired" | "lab-wired-keep" | "lab-wireless") => {
            (&[1], "Unexpected extra arguments")
        }
        Some("pki-init-ca") => (&[3], "pki-init-ca <workspace> <CA-name>"),
        Some("pki-sign") => (
            &[5, 6],
            "pki-sign <workspace> <identity> <csr> <client|server> [dns]",
        ),
        Some("pki-crl") => (&[2], "pki-crl <workspace>"),
        Some("pki-revoke") => (&[3], "pki-revoke <workspace> <identity>"),
        Some("pki-csr") => (
            &[4],
            "pki-csr <workspace> <identity> <RSA2048|RSA4096|ECCP256|ECCP384>",
        ),
        Some("pki-verify") => (
            &[4, 5],
            "pki-verify <cert> <ca> <sslclient|sslserver> [crl]",
        ),
        _ => bail!("Unknown helper action"),
    };
    if !accepted.contains(&args.len()) {
        bail!("{usage}");
    }
    Ok(())
}
/// Run by rsk-admin.service: only the web service's account may connect.
#[cfg(target_os = "linux")]
fn admin_serve() -> Result<()> {
    let web = admin::socket::uid_of("rskweb")?;
    admin::serve(Path::new("/run/radiusserverkit/admin.sock"), web)
}
#[cfg(not(target_os = "linux"))]
fn admin_serve() -> Result<()> {
    bail!("The management service runs on Linux only")
}
fn lab_mode(action: &str) -> (&'static str, bool) {
    match action {
        "lab-direct" => ("direct", false),
        "lab-wireless" => ("wireless", false),
        _ => ("wired", action == "lab-wired-keep"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(line: &str) -> Result<()> {
        check_arguments(
            &line
                .split_whitespace()
                .map(String::from)
                .collect::<Vec<_>>(),
        )
    }
    #[test]
    fn every_action_takes_a_fixed_number_of_arguments() {
        for good in [
            "init",
            "admin-serve",
            "lab-direct",
            "lab-wired-keep",
            "lab-preflight",
            "pki-init-ca d n",
            "pki-sign d i c client",
            "pki-sign d i c server dns",
            "pki-crl d",
            "pki-revoke d i",
            "pki-csr d i ECCP256",
            "pki-verify c a sslclient",
            "pki-verify c a sslclient crl",
        ] {
            assert!(check(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "rm",
            "init x",
            "admin-serve x",
            "lab-wired x",
            "pki-init-ca d",
            "pki-sign d i c",
            "pki-crl",
            "pki-revoke d",
            "pki-csr d i",
            "pki-verify c a",
        ] {
            assert!(check(bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn lab_actions_map_to_a_mode_and_whether_to_keep_it() {
        assert_eq!(lab_mode("lab-direct"), ("direct", false));
        assert_eq!(lab_mode("lab-wired"), ("wired", false));
        assert_eq!(lab_mode("lab-wired-keep"), ("wired", true));
        assert_eq!(lab_mode("lab-wireless"), ("wireless", false));
    }
}
