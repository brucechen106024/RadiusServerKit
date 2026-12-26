//! One command for a whole installation: enroll, deploy and test, stopping at the first failure.
use crate::Backend;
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

pub(crate) fn run(
    backend: Backend,
    project: &Path,
    target: Target,
    auth: SudoAuth,
    mode: Option<Mode>,
) -> Result<u8> {
    // Before anything on the host changes: a stale build would only fail at the deployment.
    (backend.verify)(project).with_context(|| {
        let rest: Vec<_> = STEPS.iter().map(|op| op.action()).collect();
        format!(
            "Stopped at verify. Completed: none. Not run: enroll, {}.",
            rest.join(", ")
        )
    })?;
    println!("== enroll");
    (backend.enroll)(target.clone()).with_context(|| halted(&[], "enroll", &STEPS))?;
    for (at, op) in STEPS.into_iter().enumerate() {
        println!("== {}", op.action());
        let mode = mode.filter(|_| op == Operation::Deploy);
        let result = (backend.execute)(target.clone(), op, project, true, auth.for_step(op), mode)
            .with_context(|| stopped(at))?;
        for line in warnings(&result) {
            (backend.say)(line);
        }
        if result.exit_code != 0 {
            println!("{}", serde_json::to_string_pretty(&result)?);
            let summary = format!("{} Exit code {}.", stopped(at), result.exit_code);
            (backend.say)(&summary);
            return Ok(1);
        }
    }
    println!("Installed and tested.");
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
    thread_local! {
        static SAID: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    fn said() -> Vec<String> {
        SAID.with(|said| said.borrow().clone())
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
            say: |line| SAID.with(|said| said.borrow_mut().push(line.into())),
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
        }
    }
    fn password() -> SudoAuth {
        SudoAuth::Password(SudoPassword::new(b"pw".to_vec()).unwrap())
    }
    fn provision(backend: Backend) -> Result<u8> {
        run(
            backend,
            Path::new("kit"),
            rsk_core::testing::target(),
            password(),
            None,
        )
    }

    #[test]
    fn it_verifies_enrolls_deploys_and_tests_with_one_password() {
        assert_eq!(provision(backend()).unwrap(), 0);
        assert_eq!(
            calls(),
            [
                "verify kit",
                "enroll 192.0.2.1",
                "check true -n",
                "deploy true pw",
                "status true -n",
                "lab-setup true pw",
                "lab-preflight true pw",
                "test true pw",
                "status true -n",
            ]
        );
    }
    #[test]
    fn only_the_deployment_is_told_the_mode() {
        let target = rsk_core::testing::target();
        let mode = Some(Mode::Developer);
        run(backend(), Path::new("kit"), target, password(), mode).unwrap();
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
        assert_eq!(calls()[2..], ["check", "deploy"]);
    }
    thread_local! {
        static FAIL_AT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }
    #[test]
    fn nothing_runs_after_whichever_step_fails() {
        let failing = Backend {
            execute: |_, op, _, _, _, _| {
                log(op.action().into());
                outcome(i32::from(calls().len() == FAIL_AT.get() + 3))
            },
            ..backend()
        };
        for at in 0..STEPS.len() {
            CALLS.with(|calls| calls.borrow_mut().clear());
            FAIL_AT.set(at);
            assert_eq!(provision(Backend { ..failing }).unwrap(), 1);
            // verify and enroll come first.
            assert_eq!(calls().len(), at + 3, "{at}: {:?}", calls());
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
