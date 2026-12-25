//! One command for a whole installation: enroll, deploy and test, stopping at the first failure.
use crate::Backend;
use anyhow::{Context, Result};
use rsk_core::{Operation, SudoAuth, Target};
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

/// What a run that ended at `STEPS[at]` did and did not do.
fn stopped(at: usize) -> String {
    let names = |steps: &[Operation]| {
        let all: Vec<_> = steps.iter().map(|op| op.action()).collect();
        if all.is_empty() {
            "none".to_string()
        } else {
            all.join(", ")
        }
    };
    let done = match at {
        0 => "enroll".to_string(),
        _ => format!("enroll, {}", names(&STEPS[..at])),
    };
    format!(
        "Stopped at {}. Completed: {done}. Not run: {}.",
        STEPS[at].action(),
        names(&STEPS[at + 1..])
    )
}

pub(crate) fn run(backend: Backend, project: &Path, target: Target, auth: SudoAuth) -> Result<u8> {
    // Before anything on the host changes: a stale build would only fail at the deployment.
    (backend.verify)(project)?;
    println!("== enroll");
    (backend.enroll)(target.clone())?;
    for (at, op) in STEPS.into_iter().enumerate() {
        println!("== {}", op.action());
        let result = (backend.execute)(target.clone(), op, project, true, auth.for_step(op))
            .with_context(|| stopped(at))?;
        if result.exit_code != 0 {
            println!("{}", serde_json::to_string_pretty(&result)?);
            eprintln!("{} Exit code {}.", stopped(at), result.exit_code);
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
            execute: |_, op, _, confirm, auth| {
                let auth = match auth {
                    SudoAuth::Password(p) => String::from_utf8_lossy(&p.line()).trim().to_string(),
                    SudoAuth::Interactive => "interactive".into(),
                    SudoAuth::NonInteractive => "-n".into(),
                };
                log(format!("{} {confirm} {auth}", op.action()));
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
    fn a_failing_step_ends_the_run() {
        let failing = Backend {
            execute: |_, op, _, _, _| {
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
            execute: |_, op, _, _, _| {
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
            execute: |_, op, _, _, _| match op {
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
    fn a_release_that_does_not_verify_touches_no_host() {
        let stale = Backend {
            verify: |_| bail!("stale release"),
            ..backend()
        };
        assert!(provision(stale).is_err());
        assert_eq!(calls(), Vec::<String>::new());
    }
}
