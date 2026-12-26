//! Building the remote sudo command line and recognising its refusals.
use rsk_core::{remote_command, SudoAuth};

/// The remote command line for a privileged operation. The password is never part of it.
pub fn sudo_command(args: &[&str], password: bool, remote_timeout: bool) -> String {
    let mut all = vec!["env", "LC_ALL=C", "sudo"];
    if password {
        // -k: a cached authorization must not make a wrong password look right.
        all.extend(["-S", "-k", "-p", ""]);
    } else {
        all.push("-n");
    }
    all.push("--");
    if remote_timeout {
        all.extend(["timeout", "--kill-after=60", "1800"]);
    }
    if password {
        // If sudo did not need the password, the script must still not be able to read it.
        all.extend(["sh", "-c", "exec </dev/null; exec \"$@\"", "sh"]);
    }
    all.extend_from_slice(args);
    remote_command(&all)
}
/// The remote command line when sudo asks in the caller's terminal. The script itself gets no
/// terminal input, and the same remote limit applies as with a supplied password.
pub(crate) fn terminal_sudo_command(args: &[&str], remote_timeout: bool) -> String {
    let mut all = vec!["sudo", "--"];
    if remote_timeout {
        all.extend(["timeout", "--kill-after=60", "1800"]);
        // timeout runs the script outside the terminal's foreground group: a read would stop it.
        all.extend(["sh", "-c", "exec </dev/null; exec \"$@\"", "sh"]);
    }
    all.extend_from_slice(args);
    remote_command(&all)
}
/// The remote command line for each way of giving the password.
pub(crate) fn sudo_line(args: &[&str], auth: &SudoAuth, remote_timeout: bool) -> String {
    match auth {
        SudoAuth::Interactive => terminal_sudo_command(args, remote_timeout),
        SudoAuth::Password(_) => sudo_command(args, true, remote_timeout),
        SudoAuth::NonInteractive => sudo_command(args, false, remote_timeout),
    }
}
/// A fixed message when sudo itself refused; its own output is not passed on.
pub fn sudo_failure(stderr: &str) -> Option<&'static str> {
    if stderr.contains("sudo: a password is required") {
        Some("sudo needs a password: use --interactive or --sudo-password-stdin, or fill in the password field")
    } else if stderr.contains("incorrect password attempt")
        || stderr.contains("no password was provided")
    {
        Some("sudo authentication failed")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsk_core::SudoPassword;

    #[test]
    fn password_command_shuts_stdin_for_the_script() {
        assert_eq!(
            sudo_command(&["bash", "/x.sh"], true, false),
            "'env' 'LC_ALL=C' 'sudo' '-S' '-k' '-p' '' '--' 'sh' '-c' 'exec </dev/null; exec \"$@\"' 'sh' 'bash' '/x.sh'"
        );
    }
    #[test]
    fn command_without_password_uses_sudo_n() {
        assert_eq!(
            sudo_command(&["bash", "/x.sh"], false, false),
            "'env' 'LC_ALL=C' 'sudo' '-n' '--' 'bash' '/x.sh'"
        );
    }
    #[test]
    fn install_is_wrapped_in_timeout() {
        for password in [true, false] {
            let command = sudo_command(&["bash", "/x.sh"], password, true);
            assert!(
                command.contains("'--' 'timeout' '--kill-after=60' '1800' "),
                "{command}"
            );
        }
    }
    #[test]
    fn a_terminal_install_keeps_the_remote_limit() {
        assert_eq!(
            terminal_sudo_command(&["bash", "/x.sh"], true),
            "'sudo' '--' 'timeout' '--kill-after=60' '1800' 'sh' '-c' 'exec </dev/null; exec \"$@\"' 'sh' 'bash' '/x.sh'"
        );
        assert_eq!(
            terminal_sudo_command(&["bash", "/x.sh"], false),
            "'sudo' '--' 'bash' '/x.sh'"
        );
    }
    #[test]
    fn sudo_failures_are_recognised() {
        for stderr in [
            "sudo: no password was provided\nsudo: 1 incorrect password attempt\n",
            "Sorry, try again.\nsudo: 1 incorrect password attempt\n",
        ] {
            assert_eq!(
                sudo_failure(stderr),
                Some("sudo authentication failed"),
                "{stderr}"
            );
        }
        let needed = sudo_failure("sudo: a password is required\n").unwrap();
        assert!(needed.contains("--sudo-password-stdin"), "{needed}");
        assert_eq!(sudo_failure("FAIL: RADIUS is not listening"), None);
    }
    #[test]
    fn every_way_of_giving_the_password_keeps_the_remote_limit() {
        let password = SudoAuth::Password(SudoPassword::new(b"pw".to_vec()).unwrap());
        for auth in [SudoAuth::Interactive, SudoAuth::NonInteractive, password] {
            let limited = sudo_line(&["true"], &auth, true);
            assert!(
                limited.contains("'timeout' '--kill-after=60' '1800'"),
                "{limited}"
            );
            assert!(!sudo_line(&["true"], &auth, false).contains("timeout"));
        }
    }
}
