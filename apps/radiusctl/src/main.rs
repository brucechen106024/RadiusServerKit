mod local;
use anyhow::{bail, Context, Result};
use clap::Parser;
use rsk_core::{load_profile, load_target, Operation, SudoAuth, SudoPassword, Target};
use rsk_ssh::Ssh;
use std::{
    io::{IsTerminal, Read},
    path::PathBuf,
    process::ExitCode,
};

#[derive(Parser)]
#[command(version, about = "RadiusServerKit Rust deployment controller")]
struct Cli {
    #[arg(
        help = "connect, check, build-linux, deploy, update, status, test, lab-preflight, lab-setup, lab-direct, lab-wired, lab-wired-keep, lab-wireless, report, rollback, repair, lab-clean, reset, uninstall, tunnel, webui, verify-release"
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
    #[arg(
        long,
        conflicts_with = "interactive",
        help = "Read the sudo password from piped stdin (for trusted callers; never an argument)"
    )]
    sudo_password_stdin: bool,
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
/// Interactive is the default when both ends are a terminal. Piped input is read only when asked for by flag.
fn cli_auth(
    op: Operation,
    confirm: bool,
    interactive: bool,
    password_stdin: bool,
    stdin_is_terminal: bool,
    stdout_is_terminal: bool,
    stdin: impl Read,
) -> Result<SudoAuth> {
    if password_stdin {
        if !op.privileged() {
            bail!(
                "{} does not use sudo; remove --sudo-password-stdin",
                op.action()
            );
        }
        if op.needs_confirmation() && !confirm {
            bail!("Explicit confirmation required: {}", op.action());
        }
        if stdin_is_terminal {
            bail!("--sudo-password-stdin needs piped input; in a terminal use --interactive");
        }
        return Ok(SudoAuth::Password(SudoPassword::read_from(stdin)?));
    }
    let can_prompt = stdin_is_terminal && stdout_is_terminal;
    Ok(if interactive || (op.privileged() && can_prompt) {
        SudoAuth::Interactive
    } else {
        SudoAuth::NonInteractive
    })
}
async fn run(cli: Cli) -> Result<u8> {
    if cli.sudo_password_stdin
        && matches!(
            cli.action.as_str(),
            "connect" | "webui" | "tunnel" | "verify-release"
        )
    {
        bail!("--sudo-password-stdin applies to remote operations only");
    }
    match cli.action.as_str() {
        "verify-release" => {
            rsk_deploy::verify_local_release(&cli.project)?;
            println!("Linux release manifest and staged inputs verified.");
            Ok(0)
        }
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
            let stdin = std::io::stdin();
            let terminal = stdin.is_terminal();
            let auth = cli_auth(
                op,
                cli.confirm,
                cli.interactive,
                cli.sudo_password_stdin,
                terminal,
                std::io::stdout().is_terminal(),
                stdin.lock(),
            )?;
            let result = rsk_deploy::run_operation(
                load_profile(op == Operation::BuildLinux)?,
                op,
                &cli.project,
                cli.confirm,
                auth,
            )?;
            println!("{}", serde_json::to_string_pretty(&result)?);
            Ok(if result.exit_code == 0 { 0 } else { 1 })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MustNotRead;
    impl std::io::Read for MustNotRead {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            panic!("stdin was read");
        }
    }
    #[test]
    fn password_flag_and_interactive_conflict() {
        let args = [
            "radiusctl",
            "repair",
            "--interactive",
            "--sudo-password-stdin",
        ];
        assert!(Cli::try_parse_from(args).is_err());
    }
    #[test]
    fn password_is_read_from_stdin_only_with_the_flag() {
        let auth = cli_auth(
            Operation::Repair,
            true,
            false,
            true,
            false,
            false,
            &b"pw\r\n"[..],
        )
        .unwrap();
        assert!(matches!(auth, SudoAuth::Password(_)));
        for interactive in [true, false] {
            cli_auth(
                Operation::Repair,
                true,
                interactive,
                false,
                false,
                false,
                MustNotRead,
            )
            .unwrap();
        }
    }
    #[test]
    fn terminal_stdin_is_refused_for_the_password_flag() {
        let error = cli_auth(
            Operation::Repair,
            true,
            false,
            true,
            true,
            true,
            MustNotRead,
        );
        assert!(error.err().unwrap().to_string().contains("--interactive"));
    }
    #[test]
    fn password_flag_is_checked_before_stdin_is_read() {
        for (op, confirm) in [(Operation::Status, true), (Operation::Repair, false)] {
            assert!(cli_auth(op, confirm, false, true, false, false, MustNotRead).is_err());
        }
    }
    #[test]
    fn terminal_without_flags_is_interactive() {
        let auth = cli_auth(
            Operation::Repair,
            true,
            false,
            false,
            true,
            true,
            MustNotRead,
        )
        .unwrap();
        assert!(matches!(auth, SudoAuth::Interactive));
    }
    #[test]
    fn redirected_output_without_flags_does_not_prompt() {
        // The sudo prompt would go into the file or pipe and the command would seem to hang.
        let auth = cli_auth(
            Operation::Repair,
            true,
            false,
            false,
            true,
            false,
            MustNotRead,
        )
        .unwrap();
        assert!(matches!(auth, SudoAuth::NonInteractive));
    }
    #[test]
    fn piped_without_flags_uses_sudo_n() {
        for op in [Operation::Repair, Operation::Status] {
            let auth = cli_auth(op, true, false, false, false, false, MustNotRead).unwrap();
            assert!(matches!(auth, SudoAuth::NonInteractive));
        }
    }
}
