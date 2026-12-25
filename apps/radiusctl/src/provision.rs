//! One command for a whole installation: enroll, deploy and test, stopping at the first failure.
use crate::Backend;
use anyhow::Result;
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

pub(crate) fn run(backend: Backend, project: &Path, target: Target, auth: SudoAuth) -> Result<u8> {
    // Before anything on the host changes: a stale build would only fail at the deployment.
    (backend.verify)(project)?;
    println!("== enroll");
    (backend.enroll)(target.clone())?;
    for op in STEPS {
        println!("== {}", op.action());
        let result = (backend.execute)(target.clone(), op, project, true, auth.for_step(op))?;
        if result.exit_code != 0 {
            println!("{}", serde_json::to_string_pretty(&result)?);
            eprintln!("Stopped at {}: exit code {}", op.action(), result.exit_code);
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
