//! Shared contracts and operation restrictions. No Python runtime.
use rand::{rngs::OsRng, RngCore};

mod admin;
mod command;
mod files;
mod mode;
mod operation;
mod process;
mod report;
mod sudo;
mod target;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
pub mod ui;
pub use admin::{AdminRequest, Job, JobState};
pub use command::{capture, capture_input, Outcome};
pub use files::{path_str, set_mode, sha256_file};
pub use mode::Mode;
pub use operation::Operation;
pub use process::{capture_deadline, status_deadline};
pub use report::{aggregate, Case, Report, Status};
pub use sudo::{SudoAuth, SudoPassword};
pub use target::{
    load_profile, load_target, save_target, state_dir, verify_target_snapshot, Target,
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub fn hex(b: &[u8]) -> String {
    b.iter()
        .map(|v| format!("{v:02x}"))
        .collect::<Vec<_>>()
        .join("")
}
pub fn random_hex(n: usize) -> String {
    let mut buf = vec![0; n];
    OsRng.fill_bytes(&mut buf);
    hex(&buf)
}
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}
pub fn remote_command(args: &[&str]) -> String {
    args.iter()
        .map(|x| shell_quote(x))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_quote_cannot_end_a_quoted_shell_argument() {
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
    }
}
