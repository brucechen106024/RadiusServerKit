//! The built program as OpenSSH runs it for a password: a prompt as its only argument.
use std::process::{Command, Output, Stdio};

fn asked(prompt: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_radiusctl"))
        .arg(prompt)
        .env(rsk_ssh::ASKPASS_SECRET, "s3cret pass!")
        // As in enrollment; a program that took this for a command would not wait on it either.
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

#[test]
fn a_password_prompt_is_answered_on_standard_output() {
    let out = asked("user@192.0.2.1's password: ");
    assert!(out.status.success(), "{out:?}");
    // Nothing else may be there: ssh takes the line as the password.
    assert_eq!(out.stdout, b"s3cret pass!\n");
}

#[test]
fn another_question_gets_no_answer() {
    let out = asked("Are you sure you want to continue connecting (yes/no/[fingerprint])? ");
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    // Silently: an ordinary run would exit 1 too, complaining about its arguments.
    assert!(out.stdout.is_empty() && out.stderr.is_empty(), "{out:?}");
}
