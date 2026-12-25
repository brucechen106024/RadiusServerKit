//! Shared contracts and operation restrictions. No Python runtime.
use anyhow::Result;
use rand::{rngs::OsRng, RngCore};
use sha2::{Digest, Sha256};
use std::{fs, io::Read, path::Path};

mod command;
mod operation;
mod process;
mod report;
mod sudo;
mod target;
pub mod ui;
pub use command::{capture, capture_input, Outcome};
pub use operation::Operation;
pub use process::capture_deadline;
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
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut f = fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut b = [0u8; 65536];
    loop {
        let n = f.read(&mut b)?;
        if n == 0 {
            break;
        }
        h.update(&b[..n]);
    }
    Ok(hex(&h.finalize()))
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
    fn quote() {
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
    }
}
