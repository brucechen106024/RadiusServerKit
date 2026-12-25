//! sudo authentication supplied by the caller. The password is never stored or printed.

use crate::Operation;
use anyhow::{bail, Result};
use std::io::Read;
use zeroize::Zeroizing;

const MAX: usize = 1024;
const BOM: &[u8] = b"\xef\xbb\xbf";

/// A sudo password held in memory only. It has no Debug, Display, Clone or Serialize, and is wiped
/// on drop. Copies made by the operating system, UI toolkits or HTTP buffers are not covered.
pub struct SudoPassword(Zeroizing<Vec<u8>>);

impl SudoPassword {
    /// Removes a leading UTF-8 BOM and one trailing line ending, then validates.
    pub fn new(raw: Vec<u8>) -> Result<Self> {
        let raw = Zeroizing::new(raw);
        let mut text = raw.strip_prefix(BOM).unwrap_or(&raw);
        if let Some(rest) = text.strip_suffix(b"\n") {
            text = rest.strip_suffix(b"\r").unwrap_or(rest);
        }
        if text.is_empty() {
            bail!("Empty sudo password");
        }
        if text.len() > MAX {
            bail!("sudo password is longer than {MAX} bytes");
        }
        if text.iter().any(|b| matches!(b, b'\r' | b'\n' | 0)) {
            bail!("sudo password must be a single line");
        }
        Ok(Self(Zeroizing::new(text.to_vec())))
    }
    /// One bounded read of everything the caller piped in.
    pub fn read_from(reader: impl Read) -> Result<Self> {
        let limit = BOM.len() + MAX + 3;
        // Preallocated so that growing the buffer does not leave copies behind.
        let mut raw = Zeroizing::new(Vec::with_capacity(limit));
        reader.take(limit as u64).read_to_end(&mut raw)?;
        if raw.len() == limit {
            bail!("sudo password is longer than {MAX} bytes");
        }
        Self::new(std::mem::take(&mut *raw))
    }
    /// The bytes sudo -S expects on its stdin.
    pub fn line(&self) -> Zeroizing<Vec<u8>> {
        let mut line = Zeroizing::new(Vec::with_capacity(self.0.len() + 1));
        line.extend_from_slice(&self.0);
        line.push(b'\n');
        line
    }
    /// A second line of defence only: the remote script never receives the password. Short values
    /// are left alone, because masking them in ordinary words would give them away.
    pub fn redact(&self, text: &str) -> String {
        match std::str::from_utf8(&self.0) {
            Ok(secret) if secret.len() >= 8 => text.replace(secret, "[redacted]"),
            _ => text.to_string(),
        }
    }
}

/// How a privileged remote operation gets its sudo authorization.
pub enum SudoAuth {
    /// sudo -n: fails when a password is required.
    NonInteractive,
    /// sudo prompts in the caller's terminal.
    Interactive,
    Password(SudoPassword),
}

impl SudoAuth {
    /// The same authorization for one step of a longer run. The password type has no Clone, so
    /// this is the only place a second copy is made, and it is wiped the same way.
    pub fn for_step(&self, op: Operation) -> Self {
        match self {
            Self::Password(secret) if op.privileged() => {
                Self::Password(SudoPassword(Zeroizing::new(secret.0.to_vec())))
            }
            Self::Interactive => Self::Interactive,
            _ => Self::NonInteractive,
        }
    }
    /// For a UI password field: nothing is sent when the field is empty or sudo is not needed.
    pub fn from_field(op: Operation, field: String) -> Result<Self> {
        let field = Zeroizing::new(field.into_bytes());
        if field.is_empty() || !op.privileged() {
            return Ok(Self::NonInteractive);
        }
        Ok(Self::Password(SudoPassword::new(field.to_vec())?))
    }
    pub fn check(&self, op: Operation) -> Result<()> {
        if matches!(self, Self::Password(_)) && !op.privileged() {
            bail!(
                "{} does not use sudo; do not supply a password",
                op.action()
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Operation;

    fn password(raw: &str) -> anyhow::Result<SudoPassword> {
        SudoPassword::new(raw.as_bytes().to_vec())
    }
    #[test]
    fn password_is_normalised() {
        for raw in ["pw", "pw\n", "pw\r\n", "\u{feff}pw\r\n"] {
            assert_eq!(password(raw).unwrap().line().as_slice(), b"pw\n", "{raw:?}");
        }
        assert_eq!(password(" p w ").unwrap().line().as_slice(), b" p w \n");
    }
    #[test]
    fn bad_passwords_are_rejected() {
        for raw in ["", "\n", "\r\n", "a\nb", "a\rb", "a\0b", "pw\n\n"] {
            assert!(password(raw).is_err(), "{raw:?}");
        }
        assert!(password(&"a".repeat(1025)).is_err());
        assert!(password(&"a".repeat(1024)).is_ok());
    }
    #[test]
    fn read_is_bounded() {
        assert!(SudoPassword::read_from(std::io::repeat(b'a')).is_err());
        let full = format!("\u{feff}{}\r\n", "a".repeat(1024));
        assert!(SudoPassword::read_from(full.as_bytes()).is_ok());
    }
    #[test]
    fn field_only_sends_a_password_for_privileged_operations() {
        let auth = SudoAuth::from_field(Operation::Repair, "pw".into()).unwrap();
        assert!(matches!(auth, SudoAuth::Password(_)));
        for (op, field) in [(Operation::Status, "pw"), (Operation::Repair, "")] {
            let auth = SudoAuth::from_field(op, field.into()).unwrap();
            assert!(matches!(auth, SudoAuth::NonInteractive));
        }
        assert!(SudoAuth::from_field(Operation::Repair, "a\nb".into()).is_err());
    }
    #[test]
    fn password_is_refused_for_unprivileged_operations() {
        let auth = SudoAuth::Password(password("pw").unwrap());
        assert!(auth.check(Operation::Status).is_err());
        assert!(auth.check(Operation::Deploy).is_ok());
        assert!(SudoAuth::Interactive.check(Operation::Status).is_ok());
    }
    #[test]
    fn short_passwords_are_not_redacted() {
        // Replacing every "ab" in ordinary text would show the reader what the password is.
        assert_eq!(
            password("ab").unwrap().redact("a stable table"),
            "a stable table"
        );
    }
    #[test]
    fn redact_replaces_the_password() {
        let secret = password("hunter2-long").unwrap();
        assert_eq!(secret.redact("x hunter2-long y"), "x [redacted] y");
    }
    #[test]
    fn one_password_serves_every_step_that_uses_sudo_and_no_other() {
        let auth = SudoAuth::Password(SudoPassword::new(b"pw".to_vec()).unwrap());
        for op in [Operation::Deploy, Operation::Test] {
            let SudoAuth::Password(copy) = auth.for_step(op) else {
                panic!("{op:?} needs the password");
            };
            assert_eq!(*copy.line(), b"pw\n");
        }
        assert!(matches!(
            auth.for_step(Operation::Status),
            SudoAuth::NonInteractive
        ));
        assert!(matches!(
            SudoAuth::Interactive.for_step(Operation::Deploy),
            SudoAuth::Interactive
        ));
    }
}
