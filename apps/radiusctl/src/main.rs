mod local;
use anyhow::{bail, Context, Result};
use clap::Parser;
use rsk_core::{load_profile, load_target, Operation, Target};
use rsk_ssh::Ssh;
use std::{path::PathBuf, process::ExitCode};

#[derive(Parser)]
#[command(version, about = "RadiusServerKit Rust deployment controller")]
struct Cli {
    #[arg(
        help = "connect, check, build-linux, deploy, update, status, test, lab-preflight, lab-setup, lab-direct, lab-wired, lab-wired-keep, lab-wireless, report, rollback, repair, lab-clean, reset, uninstall, tunnel, webui"
    )]
    action: String,
    #[arg(long)]
    host: Option<String>,
    #[arg(long)]
    username: Option<String>,
    #[arg(long, default_value_t = 22)]
    port: u16,
    #[arg(long)]
    fingerprint: Option<String>,
    #[arg(long, default_value = ".")]
    project: PathBuf,
    #[arg(long)]
    confirm: bool,
    #[arg(
        long,
        help = "Enroll dedicated Linux build profile instead of deployment profile"
    )]
    build_host: bool,
    #[arg(
        long,
        help = "Use an interactive terminal for remote sudo password prompts"
    )]
    interactive: bool,
    #[arg(long, default_value_t = 8443)]
    local_port: u16,
}
#[tokio::main]
async fn main() -> ExitCode {
    match run(Cli::parse()).await {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("{e:#}");
            ExitCode::from(1)
        }
    }
}
async fn run(cli: Cli) -> Result<u8> {
    match cli.action.as_str() {
        "connect" => {
            let target = Target {
                host: cli.host.context("--host required")?,
                username: cli.username.context("--username required")?,
                port: cli.port,
                fingerprint: cli.fingerprint.context("--fingerprint required")?,
            };
            Ssh::new(target)?.enroll(cli.build_host)?;
            println!("SSH key enrolled and verified.");
            Ok(0)
        }
        "webui" => {
            local::start(cli.project).await?;
            Ok(0)
        }
        "tunnel" => {
            Ssh::new(load_target()?)?.tunnel(cli.local_port)?;
            Ok(0)
        }
        action => {
            if cli.host.is_some() || cli.username.is_some() || cli.fingerprint.is_some() {
                bail!("Use connect to enroll target first");
            }
            let op = Operation::parse(action)?;
            let result = rsk_deploy::run_operation(
                load_profile(op == Operation::BuildLinux)?,
                op,
                &cli.project,
                cli.confirm,
                cli.interactive,
            )?;
            println!("{}", serde_json::to_string_pretty(&result)?);
            Ok(if result.exit_code == 0 { 0 } else { 1 })
        }
    }
}
