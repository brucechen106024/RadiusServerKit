mod local;
mod provision;
use anyhow::{bail, Context, Result};
use clap::Parser;
use rsk_core::{
    load_profile, load_target, Mode, Operation, Outcome, SudoAuth, SudoPassword, Target,
};
use rsk_deploy::WebAccess;
use rsk_ssh::Ssh;
use std::{
    ffi::OsString,
    io::{IsTerminal, Read},
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(Parser)]
#[command(version, about = "RadiusServerKit Rust deployment controller")]
struct Cli {
    #[arg(
        help = "provision (enroll, deploy and test), connect, check, build-linux, deploy, update, status, test, lab-preflight, lab-setup, lab-direct, lab-wired, lab-wired-keep, lab-wireless, report, rollback, repair, lab-clean, reset, uninstall, tunnel, webui, verify-release"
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
        conflicts_with = "developer",
        help = "provision, deploy, update: serve the web page to the local network, with a sign-in"
    )]
    general: bool,
    #[arg(
        long,
        help = "provision, deploy, update: serve the web page on the server itself only"
    )]
    developer: bool,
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
impl Cli {
    /// The mode asked for; with neither flag the server keeps or chooses its own.
    fn mode(&self) -> Option<Mode> {
        match (self.general, self.developer) {
            (true, _) => Some(Mode::General),
            (_, true) => Some(Mode::Developer),
            _ => None,
        }
    }
}
/// Runs one fixed operation; `rsk_deploy::run_operation` outside tests.
type Execute = fn(Target, Operation, &Path, bool, SudoAuth, Option<Mode>) -> Result<Outcome>;
/// What reaches the saved profiles and the remote hosts, for the CLI and the local WebUI.
#[derive(Clone, Copy)]
struct Backend {
    /// The enrolled target for a role.
    profile: fn(bool) -> Result<Target>,
    /// Checks that the built Linux files match the source.
    verify: fn(&Path) -> Result<()>,
    /// Enrolls the deployment target.
    enroll: fn(Target) -> Result<()>,
    /// Asks for the sudo password on the terminal without showing it.
    prompt: fn() -> Result<SudoPassword>,
    /// What provision has to say besides the step names: warnings and where it stopped.
    say: fn(&str),
    execute: Execute,
    /// Whether no release has passed its checks on the server yet; asked before a deployment.
    first_install: fn(Target) -> Result<bool>,
    /// What to tell the user about the web page after a deployment.
    welcome: fn(Target, &SudoAuth, bool, bool) -> Result<Vec<String>>,
    /// Prints on standard output, the only place the initial web password may go.
    show: fn(&str),
    /// Enrolls the deployment target, answering its login with the sudo password.
    enroll_password: fn(Target, &SudoAuth) -> Result<()>,
    /// How the web page is reached; the flag says whether this was the first installation.
    #[allow(dead_code)] // Read by the local web page.
    access: fn(Target, &SudoAuth, bool) -> Result<WebAccess>,
    /// The host key a server offers, before it is trusted.
    #[allow(dead_code)] // Read by the local web page.
    fingerprint: fn(&str, &str, u16) -> Result<String>,
}
const BACKEND: Backend = Backend {
    profile: load_profile,
    verify: rsk_deploy::verify_local_release,
    enroll: |target| Ssh::new(target)?.enroll(false),
    prompt: || SudoPassword::new(rpassword::prompt_password("sudo password: ")?.into_bytes()),
    say: |line| eprintln!("{line}"),
    execute: rsk_deploy::run_operation,
    first_install: |target| rsk_deploy::is_first_install(&Ssh::new(target)?),
    welcome: |target, auth, first, terminal| {
        let host = target.host.clone();
        rsk_deploy::welcome(&Ssh::new(target)?, auth, &host, first, terminal)
    },
    show: |line| println!("{line}"),
    enroll_password: |target, auth| match auth {
        SudoAuth::Password(password) => Ssh::new(target)?.enroll_with_password(false, password),
        _ => bail!("Enrolling without a terminal needs the password"),
    },
    access: |target, auth, first| {
        let host = target.host.clone();
        // The web page shows the password itself, so it may always be revealed to it.
        rsk_deploy::web_access(&Ssh::new(target)?, auth, &host, first, true)
    },
    fingerprint: rsk_ssh::offered_fingerprint,
};

/// What to say when OpenSSH runs this program to ask for a password, its prompt being the first
/// argument. None: an ordinary run. Some(None): another question, which gets no answer.
fn askpass_answer(secret: Option<OsString>, args: &[OsString]) -> Option<Option<String>> {
    let secret = secret?;
    let prompt = args.get(1).and_then(|prompt| prompt.to_str()).unwrap_or("");
    let prompt = prompt.trim().to_ascii_lowercase();
    // The last form is how newer OpenSSH shows a keyboard-interactive prompt.
    let password = prompt.ends_with("'s password:")
        || prompt == "password:"
        || (prompt.starts_with('(') && prompt.ends_with(") password:"));
    // The old password of an expired account ends in "old password:" and is not answered.
    Some(password.then(|| secret.into_string().ok()).flatten())
}

#[tokio::main]
async fn main() -> ExitCode {
    // Before the arguments are parsed: as askpass, the only one is OpenSSH's prompt.
    let args: Vec<_> = std::env::args_os().collect();
    if let Some(answer) = askpass_answer(std::env::var_os(rsk_ssh::ASKPASS_SECRET), &args) {
        return match answer {
            Some(password) => {
                println!("{password}");
                ExitCode::SUCCESS
            }
            None => ExitCode::from(1),
        };
    }
    let stdin = std::io::stdin();
    let stdin_is_terminal = stdin.is_terminal();
    let run = run_with(
        Cli::parse(),
        BACKEND,
        stdin,
        stdin_is_terminal,
        std::io::stdout().is_terminal(),
    );
    match run.await {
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
/// After a successful deployment: what the user needs to open the web page.
fn announce(backend: Backend, target: Target, auth: &SudoAuth, first: bool, terminal: bool) {
    match (backend.welcome)(target, auth, first, terminal) {
        Ok(lines) => {
            // Without a terminal standard output is left to the results, which may be parsed.
            let print = if terminal { backend.show } else { backend.say };
            for line in lines {
                print(&line);
            }
        }
        Err(_) => (backend.say)(&format!(
            "The deployment succeeded, but the server could not be asked for its web address.\n{}",
            rsk_deploy::password_look_up()
        )),
    }
}
/// Commands that run here rather than as a remote operation.
fn handled_locally(action: &str) -> bool {
    matches!(action, "connect" | "webui" | "tunnel" | "verify-release")
}
async fn run_with(
    cli: Cli,
    backend: Backend,
    stdin: impl Read,
    stdin_is_terminal: bool,
    stdout_is_terminal: bool,
) -> Result<u8> {
    if cli.sudo_password_stdin && handled_locally(&cli.action) {
        bail!("--sudo-password-stdin applies to remote operations only");
    }
    let mode = cli.mode();
    if mode.is_some() && !matches!(cli.action.as_str(), "provision" | "deploy" | "update") {
        bail!("--general and --developer apply to provision, deploy and update only");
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
        "provision" => {
            if cli.build_host {
                bail!("provision installs the deployment target only");
            }
            if cli.interactive {
                bail!("provision asks for the sudo password once: remove --interactive");
            }
            if !cli.confirm {
                bail!("Explicit confirmation required: provision");
            }
            let target = match (cli.host, cli.username, cli.fingerprint) {
                (None, None, None) => (backend.profile)(false)?,
                (host, username, fingerprint) => Target {
                    host: host.context("--host required")?,
                    username: username.context("--username required")?,
                    port: cli.port,
                    fingerprint: fingerprint.context("--fingerprint required")?,
                },
            };
            let auth = if !cli.sudo_password_stdin && stdin_is_terminal && stdout_is_terminal {
                SudoAuth::Password((backend.prompt)()?)
            } else {
                cli_auth(
                    Operation::Deploy,
                    true,
                    false,
                    cli.sudo_password_stdin,
                    stdin_is_terminal,
                    stdout_is_terminal,
                    stdin,
                )?
            };
            provision::on_console(
                backend,
                &cli.project,
                target,
                auth,
                mode,
                stdout_is_terminal,
                &mut |line| println!("{line}"),
            )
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
            let auth = cli_auth(
                op,
                cli.confirm,
                cli.interactive,
                cli.sudo_password_stdin,
                stdin_is_terminal,
                stdout_is_terminal,
                stdin,
            )?;
            let target = (backend.profile)(op.uses_build_profile())?;
            // Looked at before the deployment changes it, and only for one that will run: an
            // unconfirmed one is refused before anything connects.
            let deploys = matches!(op, Operation::Deploy | Operation::Update) && cli.confirm;
            let after = deploys.then(|| {
                let first = (backend.first_install)(target.clone()).unwrap_or(false);
                (target.clone(), auth.for_step(op), first)
            });
            let result = (backend.execute)(target, op, &cli.project, cli.confirm, auth, mode)?;
            println!("{}", serde_json::to_string_pretty(&result)?);
            if let (Some((target, auth, first)), 0) = (after, result.exit_code) {
                announce(backend, target, &auth, first, stdout_is_terminal);
            }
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
    fn asked(secret: Option<&str>, prompt: &str) -> Option<Option<String>> {
        let args = [OsString::from("radiusctl.exe"), OsString::from(prompt)];
        askpass_answer(secret.map(OsString::from), &args)
    }
    #[test]
    fn a_password_prompt_gets_the_password() {
        for prompt in [
            "user@host's password:",
            "user@192.0.2.1's password: ",
            "Password:",
            // How newer OpenSSH shows a keyboard-interactive prompt.
            "(user@host) Password: ",
        ] {
            let answer = asked(Some("pw 1"), prompt);
            assert_eq!(answer, Some(Some("pw 1".into())), "{prompt}");
        }
    }
    #[test]
    fn any_other_question_is_not_answered_with_the_password() {
        for prompt in [
            "Are you sure you want to continue connecting?",
            "Are you sure you want to continue connecting (yes/no/[fingerprint])? ",
            "Enter passphrase for key 'id_ed25519': ",
            "Enter user@host's old password: ",
            "Enter user@host's new password: ",
            "(user@host) New password: ",
            "Verification code: ",
            "",
        ] {
            assert_eq!(asked(Some("pw"), prompt), Some(None), "{prompt}");
        }
        let bare = [OsString::from("radiusctl.exe")];
        assert_eq!(askpass_answer(Some("pw".into()), &bare), Some(None));
    }
    #[test]
    fn without_the_secret_it_is_an_ordinary_run() {
        assert_eq!(asked(None, "user@host's password:"), None);
        assert_eq!(asked(None, "status"), None);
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

    /// Nothing here may reach a server; a test replaces what it expects to be called.
    const OFFLINE: Backend = Backend {
        profile: PROFILES,
        verify: |_| panic!("nothing may be verified"),
        enroll: |_| panic!("nothing may be enrolled"),
        prompt: || panic!("nothing may be asked"),
        say: |_| panic!("nothing to say"),
        execute: NEVER,
        first_install: |_| panic!("nothing may be looked at"),
        welcome: |_, _, _, _| panic!("nothing to welcome"),
        show: |_| panic!("nothing to show"),
        enroll_password: |_, _| panic!("the command line enrolls on the terminal"),
        access: |_, _, _| panic!("only the web page asks how the page is reached"),
        fingerprint: |_, _, _| panic!("the command line is given the fingerprint"),
    };
    const PROFILES: fn(bool) -> Result<Target> = |build| {
        let mut target = rsk_core::testing::target();
        if build {
            target.host = "192.0.2.99".into();
        }
        Ok(target)
    };
    async fn dispatch(args: &[&str], execute: Execute) -> Result<u8> {
        let cli = Cli::try_parse_from(["radiusctl"].iter().chain(args)).unwrap();
        let backend = Backend {
            profile: PROFILES,
            verify: |_| panic!("nothing may be verified"),
            enroll: |_| panic!("nothing may be enrolled"),
            prompt: || panic!("nothing may be asked"),
            say: |line| log(format!("say {line}")),
            execute,
            first_install: |target| {
                log(format!("first_install {}", target.host));
                Ok(true)
            },
            welcome: |target, auth, first, terminal| {
                log(format!(
                    "welcome {} {first} {terminal} {}",
                    target.host,
                    how(auth)
                ));
                Ok(vec!["the address".into()])
            },
            show: |line| log(format!("show {line}")),
            ..OFFLINE
        };
        run_with(cli, backend, MustNotRead, TERMINAL.get(), TERMINAL.get()).await
    }
    thread_local! {
        static LOG: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
        static TERMINAL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    fn log(entry: String) {
        LOG.with(|log| log.borrow_mut().push(entry));
    }
    fn logged() -> Vec<String> {
        LOG.with(|log| log.take())
    }
    fn how(auth: &SudoAuth) -> &'static str {
        match auth {
            SudoAuth::Interactive => "interactive",
            SudoAuth::NonInteractive => "-n",
            SudoAuth::Password(_) => "password",
        }
    }
    /// A deployment that ends with this exit code.
    fn ended(exit_code: i32) -> Result<Outcome> {
        Ok(Outcome {
            exit_code,
            stdout: String::new(),
            stderr: String::new(),
        })
    }
    const DEPLOYS: Execute = |_, op, _, _, _, _| {
        log(op.action().into());
        ended(0)
    };
    #[tokio::test]
    async fn a_deployment_is_followed_by_what_to_do_next() {
        for op in ["deploy", "update"] {
            for (terminal, auth, printed) in [(true, "interactive", "show"), (false, "-n", "say")] {
                TERMINAL.set(terminal);
                assert_eq!(dispatch(&[op, "--confirm"], DEPLOYS).await.unwrap(), 0);
                assert_eq!(
                    logged(),
                    [
                        "first_install 192.0.2.1".to_string(),
                        op.to_string(),
                        format!("welcome 192.0.2.1 true {terminal} {auth}"),
                        // Without a terminal standard output is left to the result.
                        format!("{printed} the address"),
                    ]
                );
            }
        }
    }
    #[tokio::test]
    async fn only_a_successful_deployment_says_anything() {
        let fails: Execute = |_, _, _, _, _, _| ended(2);
        assert_eq!(dispatch(&["deploy", "--confirm"], fails).await.unwrap(), 1);
        assert_eq!(logged(), ["first_install 192.0.2.1"]);
        assert_eq!(dispatch(&["status"], DEPLOYS).await.unwrap(), 0);
        assert_eq!(
            dispatch(&["repair", "--confirm"], DEPLOYS).await.unwrap(),
            0
        );
        assert_eq!(logged(), ["status", "repair"]);
        // An unconfirmed deployment is refused before anything connects.
        dispatch(&["deploy"], DEPLOYS).await.unwrap();
        assert_eq!(logged(), ["deploy"]);
    }
    #[tokio::test]
    async fn a_welcome_that_fails_leaves_the_deployment_successful() {
        let backend = Backend {
            profile: PROFILES,
            execute: DEPLOYS,
            first_install: |_| bail!("unreachable"),
            welcome: |_, _, first, _| bail!("unreachable {first}"),
            say: |line| log(line.into()),
            show: |_| panic!("nothing to show"),
            ..OFFLINE
        };
        let cli = Cli::try_parse_from(["radiusctl", "deploy", "--confirm"]).unwrap();
        let code = run_with(cli, backend, MustNotRead, true, true).await;
        assert_eq!(code.unwrap(), 0);
        let logged = logged();
        assert_eq!(logged[0], "deploy");
        assert!(logged[1].contains("deployment succeeded"), "{logged:?}");
        let look_up = "sudo cat /etc/radiusserverkit/admin-initial-password";
        assert!(logged[1].contains(look_up), "{logged:?}");
    }
    const NEVER: Execute = |_, _, _, _, _, _| panic!("nothing may run");
    /// Ends the run by saying which mode the operation was given.
    const MODE: Execute =
        |_, op, _, _, _, mode| bail!("{} {:?}", op.action(), mode.map(Mode::as_str));

    #[tokio::test]
    async fn an_operation_runs_with_its_profile_and_confirmation() {
        let echo: Execute = |target, op, project, confirm, _, _| {
            bail!(
                "{} {} {} {confirm}",
                op.action(),
                target.host,
                project.display()
            )
        };
        for (args, seen) in [
            (&["status"][..], "status 192.0.2.1 . false"),
            (&["repair", "--confirm"][..], "repair 192.0.2.1 . true"),
            (
                &["build-linux", "--confirm", "--project", "kit"][..],
                "build-linux 192.0.2.99 kit true",
            ),
        ] {
            assert_eq!(dispatch(args, echo).await.unwrap_err().to_string(), seen);
        }
    }
    #[tokio::test]
    async fn the_exit_code_says_whether_the_operation_succeeded() {
        let exits: Execute = |_, op, _, _, _, _| {
            Ok(rsk_core::Outcome {
                exit_code: if op == Operation::Status { 0 } else { 7 },
                stdout: String::new(),
                stderr: String::new(),
            })
        };
        assert_eq!(dispatch(&["status"], exits).await.unwrap(), 0);
        assert_eq!(dispatch(&["test"], exits).await.unwrap(), 1);
    }
    #[tokio::test]
    async fn a_request_that_cannot_be_right_runs_nothing() {
        for (args, reason) in [
            (&["no-such-action"][..], "Unknown"),
            (&["status", "--host", "192.0.2.5"][..], "connect"),
            (
                &["connect", "--host", "192.0.2.5"][..],
                "--username required",
            ),
            // Never dispatch webui or tunnel here: a broken guard would start the real service.
            (
                &["connect", "--sudo-password-stdin"][..],
                "remote operations only",
            ),
        ] {
            let error = dispatch(args, NEVER).await.unwrap_err().to_string();
            assert!(error.contains(reason), "{args:?}: {error}");
        }
    }
    #[tokio::test]
    async fn a_deployment_is_told_the_mode_that_was_asked_for() {
        for op in ["deploy", "update"] {
            for (flag, mode) in [
                (None, "None"),
                (Some("--general"), r#"Some("general")"#),
                (Some("--developer"), r#"Some("developer")"#),
            ] {
                let args: Vec<_> = [op, "--confirm"].into_iter().chain(flag).collect();
                let error = dispatch(&args, MODE).await.unwrap_err().to_string();
                assert_eq!(error, format!("{op} {mode}"));
            }
        }
    }
    /// What is logged by a successful `deploy` or `provision` from these two ends.
    async fn installs(
        action: &str,
        stdin_is_terminal: bool,
        stdout_is_terminal: bool,
        first_install: fn(Target) -> Result<bool>,
    ) -> Vec<String> {
        let backend = Backend {
            profile: PROFILES,
            verify: |_| Ok(()),
            enroll: |_| Ok(()),
            // provision asks when both ends are a terminal.
            prompt: || SudoPassword::new(b"typed".to_vec()),
            say: |line| log(format!("say {line}")),
            execute: DEPLOYS,
            first_install,
            welcome: |_, _, first, terminal| {
                log(format!("welcome {first} {terminal}"));
                Ok(vec!["the address".into()])
            },
            show: |line| log(format!("show {line}")),
            ..OFFLINE
        };
        let cli = Cli::try_parse_from(["radiusctl", action, "--confirm"]).unwrap();
        let run = run_with(
            cli,
            backend,
            MustNotRead,
            stdin_is_terminal,
            stdout_is_terminal,
        );
        assert_eq!(run.await.unwrap(), 0);
        let mut logged = logged();
        logged.retain(|entry| !STEPS_RUN.contains(&entry.as_str()));
        logged
    }
    const STEPS_RUN: [&str; 6] = [
        "check",
        "deploy",
        "status",
        "lab-setup",
        "lab-preflight",
        "test",
    ];
    #[tokio::test]
    async fn a_server_not_known_to_be_new_is_not_treated_as_new() {
        for action in ["deploy", "provision"] {
            // Already installed, or the look failed.
            for looked in
                [|_| Ok(false), |_| bail!("unreachable")] as [fn(Target) -> Result<bool>; 2]
            {
                let logged = installs(action, true, true, looked).await;
                assert_eq!(logged[0], "welcome false true", "{action}");
            }
            let logged = installs(action, true, true, |_| Ok(true)).await;
            assert_eq!(logged[0], "welcome true true", "{action}");
        }
    }
    #[tokio::test]
    async fn only_standard_output_decides_whether_there_is_a_terminal() {
        // The password goes to standard output: what standard input is says nothing about it.
        for action in ["deploy", "provision"] {
            for (stdin, stdout, printed) in [(true, false, "say"), (false, true, "show")] {
                assert_eq!(
                    installs(action, stdin, stdout, |_| Ok(true)).await,
                    [
                        format!("welcome true {stdout}"),
                        format!("{printed} the address"),
                    ],
                    "{action}"
                );
            }
        }
    }
    #[test]
    fn the_two_modes_cannot_both_be_asked_for() {
        let args = ["radiusctl", "deploy", "--general", "--developer"];
        let error = Cli::try_parse_from(args)
            .err()
            .expect("refused")
            .to_string();
        assert!(error.contains("cannot be used with"), "{error}");
    }
    #[tokio::test]
    async fn a_mode_is_refused_by_everything_that_does_not_deploy() {
        // Never webui or tunnel: see above.
        for action in ["status", "repair", "rollback", "connect", "verify-release"] {
            for flag in ["--general", "--developer"] {
                let args = [action, "--confirm", flag];
                let error = dispatch(&args, NEVER).await.unwrap_err().to_string();
                assert!(error.contains("provision, deploy and update"), "{error}");
            }
        }
    }

    #[test]
    fn local_commands_take_no_sudo_password() {
        for action in ["connect", "webui", "tunnel", "verify-release"] {
            assert!(handled_locally(action), "{action}");
        }
        for action in ["status", "repair", "build-linux"] {
            assert!(!handled_locally(action), "{action}");
        }
    }

    /// Records what provision reached; the failing step ends the run before anything else.
    async fn provision(args: &[&str], stdin: &[u8], terminal: bool) -> String {
        let backend = Backend {
            profile: PROFILES,
            verify: |_| Ok(()),
            enroll: |target| bail!("enroll {} {}", target.host, target.username),
            prompt: || bail!("asked"),
            say: |_| (),
            ..OFFLINE
        };
        let cli = Cli::try_parse_from(["radiusctl", "provision"].iter().chain(args)).unwrap();
        match run_with(cli, backend, stdin, terminal, terminal).await {
            Ok(code) => format!("exit {code}"),
            Err(error) => format!("{error:#}"),
        }
    }
    #[tokio::test]
    async fn provision_uses_the_given_host_or_the_saved_one() {
        let saved = provision(&["--confirm"], b"", false).await;
        assert!(saved.ends_with(": enroll 192.0.2.1 nobody"), "{saved}");
        let given = [
            "--confirm",
            "--host",
            "192.0.2.7",
            "--username",
            "other",
            "--fingerprint",
            "SHA256:x",
        ];
        let other = provision(&given, b"", false).await;
        assert!(other.ends_with(": enroll 192.0.2.7 other"), "{other}");
        let partial = provision(&["--confirm", "--host", "192.0.2.7"], b"", false).await;
        assert!(partial.contains("--username required"), "{partial}");
    }
    #[tokio::test]
    async fn provision_is_refused_without_confirmation_or_with_a_typed_password_flag() {
        let unconfirmed = provision(&[], b"", false).await;
        assert!(unconfirmed.contains("confirmation"), "{unconfirmed}");
        let typed = provision(&["--confirm", "--sudo-password-stdin"], b"pw\n", true).await;
        assert!(typed.contains("piped"), "{typed}");
        let build = provision(&["--confirm", "--build-host"], b"", false).await;
        assert!(build.contains("deployment target"), "{build}");
    }
    #[tokio::test]
    async fn provision_has_one_way_of_asking_for_the_password() {
        // --interactive would ask again at every privileged step.
        let refused = provision(&["--confirm", "--interactive"], b"", true).await;
        assert!(refused.contains("remove --interactive"), "{refused}");
    }
    #[tokio::test]
    async fn the_password_typed_at_the_start_is_the_one_the_deployment_gets() {
        let backend = Backend {
            profile: PROFILES,
            verify: |_| Ok(()),
            enroll: |_| Ok(()),
            prompt: || SudoPassword::new(b"typed".to_vec()),
            say: |_| (),
            execute: |_, op, _, _, auth, _| match (op, auth) {
                (Operation::Deploy, SudoAuth::Password(p)) => {
                    bail!("got {:?}", p.line().as_slice())
                }
                (Operation::Deploy, _) => bail!("the password was dropped"),
                _ => Ok(rsk_core::Outcome {
                    exit_code: 0,
                    stdout: String::new(),
                    stderr: String::new(),
                }),
            },
            first_install: |_| Ok(false),
            welcome: |_, _, _, _| Ok(Vec::new()),
            show: |_| (),
            ..OFFLINE
        };
        let cli = Cli::try_parse_from(["radiusctl", "provision", "--confirm"]).unwrap();
        let error = run_with(cli, backend, MustNotRead, true, true)
            .await
            .unwrap_err();
        let got = format!("got {:?}", b"typed\n");
        assert!(format!("{error:#}").ends_with(&got), "{error:#}");
    }
    #[tokio::test]
    async fn provision_passes_the_mode_to_its_deployment() {
        let backend = Backend {
            profile: PROFILES,
            verify: |_| Ok(()),
            enroll: |_| Ok(()),
            prompt: || panic!("nothing may be asked"),
            say: |_| (),
            execute: |_, op, _, _, _, mode| match op {
                Operation::Deploy => bail!("deploy {:?}", mode.map(Mode::as_str)),
                _ => Ok(rsk_core::Outcome {
                    exit_code: 0,
                    stdout: String::new(),
                    stderr: String::new(),
                }),
            },
            first_install: |_| Ok(false),
            welcome: |_, _, _, _| Ok(Vec::new()),
            show: |_| (),
            ..OFFLINE
        };
        let args = ["radiusctl", "provision", "--confirm", "--general"];
        let cli = Cli::try_parse_from(args).unwrap();
        let error = run_with(cli, backend, MustNotRead, false, false)
            .await
            .unwrap_err();
        let error = format!("{error:#}");
        assert!(error.ends_with(r#"deploy Some("general")"#), "{error}");
    }
    #[tokio::test]
    async fn provision_in_a_terminal_asks_for_the_password_before_it_starts() {
        assert_eq!(provision(&["--confirm"], b"", true).await, "asked");
    }
}
