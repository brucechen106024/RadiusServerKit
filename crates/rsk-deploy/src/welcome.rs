//! What a user is told after a deployment: where the web page is and, once, how to sign in to it.
use anyhow::{bail, Result};
use rsk_core::{Mode, SudoAuth};
use rsk_ssh::Remote;

const CURRENT: &str = "/opt/radiusserverkit/current";
const UNVERIFIED: &str = "/opt/radiusserverkit/current/.unverified";
const PREVIOUS: &str = "/opt/radiusserverkit/previous";
const MODE: &str = "/etc/radiusserverkit/mode";
const PASSWORD: &str = "/etc/radiusserverkit/admin-initial-password";

/// Whether no release has passed its checks on the server yet, so a failed first deployment that
/// is run again still counts. Ask before deploying.
pub fn is_first_install(remote: &dyn Remote) -> Result<bool> {
    // `previous` only ever names a release that passed, and `current` is marked until it does.
    Ok(!exists(remote, PREVIOUS)? && (exists(remote, UNVERIFIED)? || !exists(remote, CURRENT)?))
}

fn exists(remote: &dyn Remote, path: &str) -> Result<bool> {
    match remote.exec(&["test", "-e", path], false)?.exit_code {
        0 => Ok(true),
        1 => Ok(false),
        code => bail!("Could not look at the server: exit {code}"),
    }
}

/// The lines to print after a successful deployment; none in developer mode.
///
/// The password is in them only for a first installation whose output is a `terminal`, so they
/// must then be printed there and nowhere else.
pub fn welcome(
    remote: &dyn Remote,
    auth: &SudoAuth,
    host: &str,
    first: bool,
    terminal: bool,
) -> Result<Vec<String>> {
    if !general(remote)? {
        return Ok(Vec::new());
    }
    let address = if host.contains(':') {
        format!("https://[{host}]")
    } else {
        format!("https://{host}")
    };
    let mut lines = vec![
        format!("Web page: {address} (from a computer on the same private network)"),
        "Sign in as: admin".to_string(),
    ];
    if first {
        lines.push(
            "The browser warns about the certificate the first time: the server made its own."
                .into(),
        );
    }
    let shown = (first && terminal)
        .then(|| initial_password(remote, auth))
        .flatten();
    match shown {
        Some(line) => lines.push(line),
        None => lines.push(password_look_up()),
    }
    Ok(lines)
}

/// How to find the initial web password, for when it is not shown.
pub fn password_look_up() -> String {
    format!("Initial password, if it has not been changed: run on the server: sudo cat {PASSWORD}")
}

/// Whether the server is in general mode; without a readable mode file it is not.
fn general(remote: &dyn Remote) -> Result<bool> {
    let out = remote.exec(&["cat", MODE], false)?;
    match out.exit_code {
        0 => Ok(Mode::parse(out.stdout.trim()).ok() == Some(Mode::General)),
        1 => Ok(false),
        code => bail!("Could not read the server's mode: exit {code}"),
    }
}

/// The line about the initial password, or nothing when it could not be read. Why is not said:
/// the deployment itself succeeded, and no output of this read may be passed on.
fn initial_password(remote: &dyn Remote, auth: &SudoAuth) -> Option<String> {
    const LABEL: &str = "Initial password (shown only this once): ";
    if matches!(auth, SudoAuth::Interactive) {
        // Nothing is captured while sudo asks in the terminal: the server writes the line.
        let script = format!("printf '%s' '{LABEL}' && cat {PASSWORD}");
        let out = remote.exec_sudo(&["sh", "-c", &script], auth, false).ok()?;
        return (out.exit_code == 0).then(|| "The initial password is shown above.".into());
    }
    let out = remote.exec_sudo(&["cat", PASSWORD], auth, false).ok()?;
    let secret = out.stdout.trim();
    let plain = !secret.is_empty() && secret.bytes().all(|b| b.is_ascii_graphic());
    (out.exit_code == 0 && plain).then(|| format!("{LABEL}{secret}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsk_core::SudoPassword;
    use rsk_ssh::testing::FakeRemote;

    const SECRET: &str = "0123456789abcdef0123456789abcdef01234567";
    const READ: &str = "sudo cat /etc/radiusserverkit/admin-initial-password";
    const LOOK_UP: &str = "sudo cat /etc/radiusserverkit/admin-initial-password";

    fn server(mode: &str) -> FakeRemote {
        let remote = FakeRemote::new();
        remote.reply("cat /etc/radiusserverkit/mode", 0, mode);
        remote.reply(
            "cat /etc/radiusserverkit/admin-initial-password",
            0,
            &format!("{SECRET}\n"),
        );
        remote
    }
    fn password() -> SudoAuth {
        SudoAuth::Password(SudoPassword::new(b"synthetic".to_vec()).unwrap())
    }
    fn told(remote: &FakeRemote, auth: &SudoAuth, first: bool, terminal: bool) -> String {
        welcome(remote, auth, "192.0.2.1", first, terminal)
            .unwrap()
            .join("\n")
    }
    fn used_sudo(remote: &FakeRemote) -> bool {
        remote.called("sudo")
    }

    #[test]
    fn an_installation_is_first_until_a_release_has_passed_its_checks() {
        const PREVIOUS: &str = "test -e /opt/radiusserverkit/previous";
        const MARK: &str = "test -e /opt/radiusserverkit/current/.unverified";
        const CURRENT: &str = "test -e /opt/radiusserverkit/current";
        // What exists: `previous`, the mark on `current`, `current`.
        for (server, previous, mark, current, first) in [
            ("fresh machine", false, false, false, true),
            ("failed first attempt", false, true, true, true),
            ("verified install", false, false, true, false),
            ("interrupted upgrade", true, true, true, false),
        ] {
            let remote = FakeRemote::new();
            // The mark goes first: the fake matches by prefix.
            for (command, exists) in [(PREVIOUS, previous), (MARK, mark), (CURRENT, current)] {
                remote.reply(command, i32::from(!exists), "");
            }
            assert_eq!(is_first_install(&remote).unwrap(), first, "{server}");
            assert!(!used_sudo(&remote), "{:?}", remote.calls());
        }
        // A lost connection says nothing about the server.
        let lost = FakeRemote::new();
        lost.reply("test", 255, "");
        assert!(is_first_install(&lost).is_err());
    }
    #[test]
    fn developer_mode_has_nothing_to_say() {
        // A server without a mode file is in developer mode, as for the programs on it.
        for (code, mode) in [(0, "developer\n"), (1, ""), (0, "public\n")] {
            let remote = FakeRemote::new();
            remote.reply("cat /etc/radiusserverkit/mode", code, mode);
            let lines = welcome(&remote, &password(), "192.0.2.1", true, true).unwrap();
            assert!(lines.is_empty(), "{mode}: {lines:?}");
            assert!(!used_sudo(&remote));
        }
    }
    #[test]
    fn a_mode_that_cannot_be_asked_for_is_an_error() {
        let remote = FakeRemote::new();
        remote.reply("cat", 255, "");
        assert!(welcome(&remote, &password(), "192.0.2.1", true, true).is_err());
    }
    #[test]
    fn general_mode_is_told_the_address_of_the_page() {
        let remote = server("general\n");
        for (host, address) in [
            ("192.0.2.1", "https://192.0.2.1"),
            ("radius.lab", "https://radius.lab"),
            ("2001:db8::1", "https://[2001:db8::1]"),
        ] {
            let lines = welcome(&remote, &password(), host, false, false).unwrap();
            assert!(lines.join("\n").contains(address), "{lines:?}");
        }
    }
    #[test]
    fn a_first_installation_on_a_terminal_is_shown_the_password_once() {
        for auth in [password(), SudoAuth::NonInteractive] {
            let remote = server("general\n");
            let text = told(&remote, &auth, true, true);
            assert_eq!(text.matches(SECRET).count(), 1, "{text}");
            assert!(text.contains("admin"), "{text}");
            let reads = remote.calls().iter().filter(|c| *c == READ).count();
            assert_eq!(reads, 1, "{:?}", remote.calls());
        }
    }
    #[test]
    fn otherwise_nothing_uses_sudo_and_only_the_way_to_look_is_given() {
        for (first, terminal) in [(false, true), (true, false), (false, false)] {
            let remote = server("general\n");
            let text = told(&remote, &password(), first, terminal);
            assert!(!used_sudo(&remote), "{:?}", remote.calls());
            assert!(!text.contains(SECRET), "{text}");
            assert!(text.contains(LOOK_UP), "{text}");
        }
    }
    #[test]
    fn a_password_that_cannot_be_read_leaves_the_way_to_look() {
        let file = "cat /etc/radiusserverkit/admin-initial-password";
        let remote = FakeRemote::new();
        remote.reply("cat /etc/radiusserverkit/mode", 0, "general\n");
        remote.fail(file, "sudo authentication failed");
        assert!(told(&remote, &password(), true, true).contains(LOOK_UP));
        // Nothing but one plain word is taken for a password.
        for (code, output) in [(1, SECRET), (0, ""), (0, "two words"), (0, "a\u{1b}[2J")] {
            let remote = FakeRemote::new();
            remote.reply("cat /etc/radiusserverkit/mode", 0, "general\n");
            remote.reply(file, code, output);
            let text = told(&remote, &password(), true, true);
            assert!(text.contains(LOOK_UP), "{output:?}: {text}");
            assert!(output.is_empty() || !text.contains(output), "{text}");
        }
    }
    #[test]
    fn with_sudo_asking_in_the_terminal_the_server_prints_the_password_itself() {
        // What such a run prints is not captured, so there is nothing here to repeat.
        let remote = server("general\n");
        remote.reply("sh -c", 0, "Interactive operation finished");
        let text = told(&remote, &SudoAuth::Interactive, true, true);
        assert!(text.contains("shown above"), "{text}");
        assert!(!text.contains("Interactive operation"), "{text}");
        let sudo: Vec<_> = remote
            .calls()
            .into_iter()
            .filter(|c| c.starts_with("sudo"))
            .collect();
        assert_eq!(sudo.len(), 1, "{sudo:?}");
        assert!(
            sudo[0].ends_with("cat /etc/radiusserverkit/admin-initial-password"),
            "{sudo:?}"
        );
        let refused = server("general\n");
        refused.fail("sh -c", "Remote operation failed: exit status: 1");
        let text = told(&refused, &SudoAuth::Interactive, true, true);
        assert!(text.contains(LOOK_UP), "{text}");
        assert!(!text.contains("shown above"), "{text}");
    }
}
