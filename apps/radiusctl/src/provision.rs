//! One command for a whole installation: enroll, deploy and test, stopping at the first failure.
use crate::{announce, Backend};
use anyhow::{Context, Result};
use rsk_core::{Mode, Operation, Outcome, SudoAuth, Target};
use std::path::Path;

/// In order. Status follows the deployment and again the tests, which start and stop services.
const STEPS: [Operation; 7] = [
    Operation::Check,
    Operation::Deploy,
    Operation::Status,
    Operation::LabSetup,
    Operation::LabPreflight,
    Operation::Test,
    Operation::Status,
];

/// The names of the steps a run reports, in order.
pub(crate) fn step_names() -> impl Iterator<Item = &'static str> {
    ["verify", "enroll"]
        .into_iter()
        .chain(STEPS.iter().map(|op| op.action()))
}

/// What a run that ended at `at` did and did not do.
fn halted(done: &[&str], at: &str, rest: &[Operation]) -> String {
    let list = |names: Vec<&str>| {
        if names.is_empty() {
            "none".to_string()
        } else {
            names.join(", ")
        }
    };
    format!(
        "Stopped at {at}. Completed: {}. Not run: {}.",
        list(done.to_vec()),
        list(rest.iter().map(|op| op.action()).collect())
    )
}
fn stopped(at: usize) -> String {
    let done: Vec<_> = std::iter::once("enroll")
        .chain(STEPS[..at].iter().map(|op| op.action()))
        .collect();
    halted(&done, STEPS[at].action(), &STEPS[at + 1..])
}
/// The warnings a step printed; the rest of a successful step's output is not repeated.
fn warnings(result: &Outcome) -> impl Iterator<Item = &str> {
    result
        .stdout
        .lines()
        .chain(result.stderr.lines())
        .filter(|line| line.starts_with("WARNING:"))
}

/// What a run reports as it goes; the command line and the web page each present it themselves.
pub(crate) enum Event<'a> {
    /// A step is starting. "verify" comes first and is only shown by the web page.
    Step(&'a str),
    /// A warning printed by a step.
    Warning(&'a str),
    /// A step exited nonzero, which ends the run.
    Failed {
        result: &'a Outcome,
        summary: &'a str,
    },
    /// The deployment succeeded; reported even when a later step did not.
    Installed { first: bool, auth: &'a SudoAuth },
    /// Every step succeeded.
    Done,
}

/// How the SSH login that enrolls the key is answered.
pub(crate) enum Login {
    /// OpenSSH asks on the terminal.
    Console,
    /// With the sudo password, for a caller that has no terminal.
    Password,
}

pub(crate) fn run(
    backend: Backend,
    project: &Path,
    target: Target,
    auth: SudoAuth,
    mode: Option<Mode>,
    login: Login,
    report: &mut dyn FnMut(Event),
) -> Result<u8> {
    report(Event::Step("verify"));
    // Before anything on the host changes: a stale build would only fail at the deployment.
    (backend.verify)(project).with_context(|| {
        let rest: Vec<_> = STEPS.iter().map(|op| op.action()).collect();
        format!(
            "Stopped at verify. Completed: none. Not run: enroll, {}.",
            rest.join(", ")
        )
    })?;
    report(Event::Step("enroll"));
    match login {
        Login::Console => (backend.enroll)(target.clone()),
        Login::Password => (backend.enroll_password)(target.clone(), &auth),
    }
    .with_context(|| halted(&[], "enroll", &STEPS))?;
    let mut installed = None;
    let result = steps(
        backend,
        project,
        &target,
        &auth,
        mode,
        &mut installed,
        report,
    );
    // Also when a later step failed: the next run is no longer a first installation.
    if let Some(first) = installed {
        report(Event::Installed { first, auth: &auth });
    }
    if matches!(result, Ok(0)) {
        report(Event::Done);
    }
    result
}

/// `run` as the command line presents it: step names and results go to `print`, and the web
/// address follows once the run has ended.
pub(crate) fn on_console(
    backend: Backend,
    project: &Path,
    target: Target,
    auth: SudoAuth,
    mode: Option<Mode>,
    terminal: bool,
    print: &mut dyn FnMut(&str),
) -> Result<u8> {
    let mut installed = None;
    let result = run(
        backend,
        project,
        target.clone(),
        auth,
        mode,
        Login::Console,
        &mut |event| match event {
            Event::Step("verify") => {}
            Event::Step(name) => print(&format!("== {name}")),
            Event::Warning(line) => (backend.say)(line),
            Event::Failed { result, summary } => {
                // Numbers and strings only: serializing cannot fail.
                if let Ok(json) = serde_json::to_string_pretty(result) {
                    print(&json);
                }
                (backend.say)(summary);
            }
            Event::Installed { first, auth } => {
                installed = Some((first, auth.for_step(Operation::Deploy)));
            }
            Event::Done => print("Installed and tested."),
        },
    );
    if let Some((first, auth)) = installed {
        announce(backend, target, &auth, first, terminal);
    }
    result
}

/// Runs `STEPS`. `installed` is set once the deployment succeeded, to whether it was the first.
fn steps(
    backend: Backend,
    project: &Path,
    target: &Target,
    auth: &SudoAuth,
    mode: Option<Mode>,
    installed: &mut Option<bool>,
    report: &mut dyn FnMut(Event),
) -> Result<u8> {
    let mut first = false;
    for (at, op) in STEPS.into_iter().enumerate() {
        report(Event::Step(op.action()));
        if op == Operation::Deploy {
            // Not knowing only means that the password is not shown.
            first = (backend.first_install)(target.clone()).unwrap_or(false);
        }
        let mode = mode.filter(|_| op == Operation::Deploy);
        let result = (backend.execute)(target.clone(), op, project, true, auth.for_step(op), mode)
            .with_context(|| stopped(at))?;
        if op == Operation::Deploy && result.exit_code == 0 {
            *installed = Some(first);
        }
        for line in warnings(&result) {
            report(Event::Warning(line));
        }
        if result.exit_code != 0 {
            let summary = format!("{} Exit code {}.", stopped(at), result.exit_code);
            report(Event::Failed {
                result: &result,
                summary: &summary,
            });
            return Ok(1);
        }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::bail;
    use rsk_core::{Outcome, SudoPassword};
    use std::cell::RefCell;

    thread_local! {
        static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }
    fn log(call: String) {
        CALLS.with(|calls| calls.borrow_mut().push(call));
    }
    fn calls() -> Vec<String> {
        CALLS.with(|calls| calls.borrow().clone())
    }
    fn outcome(exit_code: i32) -> Result<Outcome> {
        Ok(Outcome {
            exit_code,
            stdout: String::new(),
            stderr: String::new(),
        })
    }
    /// What went to stderr. It is logged with the other calls, so the order with stdout shows.
    fn said() -> Vec<String> {
        calls()
            .iter()
            .filter_map(|call| call.strip_prefix("say ").map(String::from))
            .collect()
    }
    fn backend() -> Backend {
        Backend {
            profile: |_| Ok(rsk_core::testing::target()),
            verify: |project| {
                log(format!("verify {}", project.display()));
                Ok(())
            },
            enroll: |target| {
                log(format!("enroll {}", target.host));
                Ok(())
            },
            prompt: || SudoPassword::new(b"typed".to_vec()),
            say: |line| log(format!("say {line}")),
            execute: |_, op, _, confirm, auth, mode| {
                let auth = match auth {
                    SudoAuth::Password(p) => String::from_utf8_lossy(&p.line()).trim().to_string(),
                    SudoAuth::Interactive => "interactive".into(),
                    SudoAuth::NonInteractive => "-n".into(),
                };
                let mode = mode.map_or(String::new(), |m| format!(" {}", m.as_str()));
                log(format!("{} {confirm} {auth}{mode}", op.action()));
                outcome(0)
            },
            first_install: |_| {
                log("first_install".into());
                Ok(true)
            },
            welcome: |target, auth, first, terminal| {
                let auth = match auth {
                    SudoAuth::Password(p) => String::from_utf8_lossy(&p.line()).trim().to_string(),
                    _ => "no password".into(),
                };
                log(format!("welcome {} {first} {terminal} {auth}", target.host));
                Ok(vec!["the address".into()])
            },
            show: |line| log(format!("show {line}")),
            enroll_password: |target, auth| {
                let auth = match auth {
                    SudoAuth::Password(p) => String::from_utf8_lossy(&p.line()).trim().to_string(),
                    _ => "no password".into(),
                };
                log(format!("enroll_password {} {auth}", target.host));
                Ok(())
            },
            access: |_, _, _| panic!("provision itself does not ask how the page is reached"),
            fingerprint: |_, _, _| panic!("provision is given the fingerprint"),
        }
    }
    fn password() -> SudoAuth {
        SudoAuth::Password(SudoPassword::new(b"pw".to_vec()).unwrap())
    }
    fn console(backend: Backend, mode: Option<Mode>, terminal: bool) -> Result<u8> {
        on_console(
            backend,
            Path::new("kit"),
            rsk_core::testing::target(),
            password(),
            mode,
            terminal,
            &mut |line| log(format!("print {line}")),
        )
    }
    /// The calls of a console run without what it printed.
    fn reached() -> Vec<String> {
        let mut calls = calls();
        calls.retain(|call| !call.starts_with("print ") && !call.starts_with("say "));
        calls
    }
    fn provision(backend: Backend) -> Result<u8> {
        console(backend, None, true)
    }
    /// What a run reports, in order with what it calls.
    fn events(backend: Backend, login: Login) -> Result<u8> {
        run(
            backend,
            Path::new("kit"),
            rsk_core::testing::target(),
            password(),
            None,
            login,
            &mut |event| {
                log(match event {
                    Event::Step(name) => format!("step {name}"),
                    Event::Warning(line) => format!("warning {line}"),
                    Event::Failed { result, summary } => {
                        format!("failed {} {summary}", result.exit_code)
                    }
                    Event::Installed { first, auth } => {
                        let auth = matches!(auth, SudoAuth::Password(_));
                        format!("installed {first} {auth}")
                    }
                    Event::Done => "done".into(),
                })
            },
        )
    }
    /// Only what was reported.
    fn reported() -> Vec<String> {
        let kinds = ["step ", "warning ", "failed ", "installed ", "done"];
        let mut calls = calls();
        calls.retain(|call| kinds.iter().any(|kind| call.starts_with(kind)));
        calls
    }
    const EVERY_STEP: [&str; 9] = [
        "step verify",
        "step enroll",
        "step check",
        "step deploy",
        "step status",
        "step lab-setup",
        "step lab-preflight",
        "step test",
        "step status",
    ];

    #[test]
    fn the_listed_steps_are_the_reported_ones() {
        let listed: Vec<_> = step_names().map(|name| format!("step {name}")).collect();
        assert_eq!(listed, EVERY_STEP);
    }
    #[test]
    fn each_step_is_reported_then_the_installation_and_the_end() {
        assert_eq!(events(backend(), Login::Console).unwrap(), 0);
        let expected: Vec<_> = EVERY_STEP
            .into_iter()
            .chain(["installed true true", "done"])
            .collect();
        assert_eq!(reported(), expected);
        // Each step is named before it starts.
        assert_eq!(
            calls()[..4],
            [
                "step verify",
                "verify kit",
                "step enroll",
                "enroll 192.0.2.1"
            ]
        );
    }
    #[test]
    fn a_step_failing_after_the_deployment_still_reports_the_installation() {
        let exits = Backend {
            execute: |_, op, _, _, _, _| {
                let mut out = outcome(i32::from(op == Operation::LabSetup) * 3)?;
                if op == Operation::LabSetup {
                    out.stderr = "WARNING: half done\n".into();
                }
                Ok(out)
            },
            ..backend()
        };
        assert_eq!(events(exits, Login::Console).unwrap(), 1);
        let summary = format!("failed 3 {} Exit code 3.", stopped(3));
        let expected: Vec<_> = EVERY_STEP[..6]
            .iter()
            .copied()
            .chain([
                "warning WARNING: half done",
                &summary,
                "installed true true",
            ])
            .collect();
        assert_eq!(reported(), expected);

        CALLS.with(|calls| calls.borrow_mut().clear());
        let lost = Backend {
            execute: |_, op, _, _, _, _| match op {
                Operation::LabSetup => bail!("lost"),
                _ => outcome(0),
            },
            ..backend()
        };
        assert!(events(lost, Login::Console).is_err());
        assert_eq!(
            reported()[reported().len() - 2..],
            ["step lab-setup", "installed true true"]
        );
    }
    #[test]
    fn a_password_login_enrolls_with_the_password() {
        assert_eq!(events(backend(), Login::Password).unwrap(), 0);
        let enrolled: Vec<_> = calls()
            .into_iter()
            .filter(|call| call.starts_with("enroll"))
            .collect();
        assert_eq!(enrolled, ["enroll_password 192.0.2.1 pw"]);
        CALLS.with(|calls| calls.borrow_mut().clear());
        let refused = Backend {
            enroll_password: |_, _| bail!("login failed"),
            ..backend()
        };
        let error = format!("{:#}", events(refused, Login::Password).unwrap_err());
        assert!(error.starts_with("Stopped at enroll."), "{error}");
        assert_eq!(reported(), ["step verify", "step enroll"]);
    }
    #[test]
    fn the_console_prints_the_steps_then_the_end_then_the_address() {
        assert_eq!(provision(backend()).unwrap(), 0);
        let mut printed = calls();
        printed.retain(|call| call.starts_with("print ") || call.starts_with("show "));
        assert_eq!(
            printed,
            [
                "print == enroll",
                "print == check",
                "print == deploy",
                "print == status",
                "print == lab-setup",
                "print == lab-preflight",
                "print == test",
                "print == status",
                "print Installed and tested.",
                "show the address",
            ]
        );
    }
    #[test]
    fn the_console_shows_a_failing_step_its_warnings_then_the_result_then_where_it_stopped() {
        fn failed() -> Result<Outcome> {
            Ok(Outcome {
                stderr: "WARNING: half done\n".into(),
                ..outcome(2)?
            })
        }
        let failing = Backend {
            execute: |_, op, _, _, _, _| match op {
                Operation::Check => failed(),
                _ => outcome(0),
            },
            ..backend()
        };
        assert_eq!(provision(failing).unwrap(), 1);
        let result = serde_json::to_string_pretty(&failed().unwrap()).unwrap();
        let mut shown = calls();
        shown.retain(|call| call.starts_with("print ") || call.starts_with("say "));
        assert_eq!(
            shown,
            [
                "print == enroll".to_string(),
                "print == check".to_string(),
                "say WARNING: half done".to_string(),
                format!("print {result}"),
                format!("say {} Exit code 2.", stopped(0)),
            ]
        );
    }

    #[test]
    fn it_verifies_enrolls_deploys_and_tests_with_one_password() {
        assert_eq!(provision(backend()).unwrap(), 0);
        assert_eq!(
            reached(),
            [
                "verify kit",
                "enroll 192.0.2.1",
                "check true -n",
                "first_install",
                "deploy true pw",
                "status true -n",
                "lab-setup true pw",
                "lab-preflight true pw",
                "test true pw",
                "status true -n",
                "welcome 192.0.2.1 true true pw",
                "show the address",
            ]
        );
    }
    #[test]
    fn only_the_deployment_is_told_the_mode() {
        console(backend(), Some(Mode::Developer), false).unwrap();
        let told: Vec<_> = calls()
            .into_iter()
            .filter(|call| call.ends_with(" developer"))
            .collect();
        assert_eq!(told, ["deploy true pw developer"]);
    }
    #[test]
    fn a_failing_step_ends_the_run() {
        let failing = Backend {
            execute: |_, op, _, _, _, _| {
                log(op.action().into());
                outcome(if op == Operation::Deploy { 2 } else { 0 })
            },
            ..backend()
        };
        assert_eq!(provision(failing).unwrap(), 1);
        // Nothing was installed, so there is nothing to say about it.
        assert_eq!(reached()[2..], ["check", "first_install", "deploy"]);
    }
    #[test]
    fn the_address_is_told_even_when_a_step_after_the_deployment_fails() {
        // The next run is no longer a first installation: this is the only chance.
        let failing = Backend {
            execute: |_, op, _, _, _, _| match op {
                Operation::LabSetup => bail!("lost"),
                _ => outcome(0),
            },
            ..backend()
        };
        let exits = Backend {
            execute: |_, op, _, _, _, _| outcome(i32::from(op == Operation::Test)),
            ..backend()
        };
        for stopped in [failing, exits] {
            CALLS.with(|calls| calls.borrow_mut().clear());
            assert_ne!(provision(stopped).ok(), Some(0));
            assert_eq!(
                reached()[reached().len() - 2..],
                ["welcome 192.0.2.1 true true pw", "show the address"]
            );
        }
    }
    thread_local! {
        static FAIL_AT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }
    #[test]
    fn nothing_runs_after_whichever_step_fails() {
        let failing = Backend {
            execute: |_, op, _, _, _, _| {
                log(op.action().into());
                outcome(i32::from(reached().len() == FAIL_AT.get() + 3))
            },
            first_install: |_| Ok(false),
            welcome: |_, _, _, _| Ok(Vec::new()),
            ..backend()
        };
        for at in 0..STEPS.len() {
            CALLS.with(|calls| calls.borrow_mut().clear());
            FAIL_AT.set(at);
            assert_eq!(provision(Backend { ..failing }).unwrap(), 1);
            // verify and enroll come first.
            assert_eq!(reached().len(), at + 3, "{at}: {:?}", calls());
        }
    }
    #[test]
    fn a_stopped_run_names_the_step_and_what_did_not_run() {
        assert_eq!(
            stopped(4),
            "Stopped at lab-preflight. Completed: enroll, check, deploy, status, lab-setup. Not run: test, status."
        );
        let failing = Backend {
            execute: |_, op, _, _, _, _| match op {
                Operation::Deploy => bail!("sudo authentication failed"),
                _ => outcome(0),
            },
            ..backend()
        };
        let error = format!("{:#}", provision(failing).unwrap_err());
        assert!(
            error.starts_with("Stopped at deploy. Completed: enroll, check."),
            "{error}"
        );
        assert!(error.ends_with("sudo authentication failed"), "{error}");
    }
    #[test]
    fn warnings_of_a_step_that_succeeded_are_passed_on() {
        let warned = Backend {
            execute: |_, op, _, _, _, _| {
                let mut out = outcome(0)?;
                if op == Operation::Deploy {
                    out.stdout = "unpacked\n".into();
                    out.stderr = "noise\nWARNING: proxying is still on\n".into();
                }
                Ok(out)
            },
            ..backend()
        };
        assert_eq!(provision(warned).unwrap(), 0);
        assert_eq!(said(), ["WARNING: proxying is still on"]);
    }
    #[test]
    fn a_step_that_exits_nonzero_is_named_along_with_what_did_not_run() {
        let failing = Backend {
            execute: |_, op, _, _, _, _| outcome(i32::from(op == Operation::Deploy) * 2),
            ..backend()
        };
        assert_eq!(provision(failing).unwrap(), 1);
        assert_eq!(said(), [format!("{} Exit code 2.", stopped(1))]);
    }
    #[test]
    fn a_run_that_fails_before_its_first_step_says_that_nothing_else_ran() {
        let all = "check, deploy, status, lab-setup, lab-preflight, test, status.";
        let stale = Backend {
            verify: |_| bail!("stale release"),
            ..backend()
        };
        let error = format!("{:#}", provision(stale).unwrap_err());
        assert_eq!(
            error,
            format!("Stopped at verify. Completed: none. Not run: enroll, {all}: stale release")
        );
        let refused = Backend {
            enroll: |_| bail!("login failed"),
            ..backend()
        };
        let error = format!("{:#}", provision(refused).unwrap_err());
        assert_eq!(
            error,
            format!("Stopped at enroll. Completed: none. Not run: {all}: login failed")
        );
    }
    #[test]
    fn a_release_that_does_not_verify_touches_no_host() {
        let stale = Backend {
            verify: |_| bail!("stale release"),
            ..backend()
        };
        assert!(provision(stale).is_err());
        assert_eq!(calls(), Vec::<String>::new());
    }
}
