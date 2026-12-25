//! Running external tools and capturing their result.
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    io::Write,
    process::{Command, Stdio},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Outcome {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}
impl Outcome {
    pub fn ensure(self, label: &str) -> Result<Self> {
        if self.exit_code != 0 {
            bail!("{label}: exit {}; {}", self.exit_code, self.stderr.trim());
        }
        Ok(self)
    }
}
pub fn capture(cmd: &mut Command) -> Result<Outcome> {
    let out = cmd.output().context("Failed to start external tool")?;
    Ok(Outcome {
        exit_code: out.status.code().unwrap_or(1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}
pub fn capture_input(cmd: &mut Command, input: &[u8]) -> Result<Outcome> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stream = child
        .stdin
        .take()
        .ok_or_else(|| anyhow!("stdin unavailable"))?;
    stream.write_all(input)?;
    drop(stream);
    let out = child.wait_with_output()?;
    Ok(Outcome {
        exit_code: out.status.code().unwrap_or(1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::shell;

    #[test]
    fn exit_code_and_output_are_captured() {
        let out = capture(&mut shell("echo seen& exit 3", "echo seen; exit 3")).unwrap();
        assert_eq!((out.exit_code, out.stdout.trim()), (3, "seen"));
    }
    #[test]
    fn a_failure_names_the_step() {
        let out = capture(&mut shell("exit 4", "exit 4")).unwrap();
        let error = out.ensure("pack source").unwrap_err().to_string();
        assert!(error.starts_with("pack source: exit 4"), "{error}");
    }
    #[test]
    fn input_reaches_the_child() {
        let out = capture_input(&mut shell("findstr .", "cat"), b"line\n").unwrap();
        assert_eq!(out.stdout.trim(), "line");
    }
    #[test]
    fn a_missing_tool_is_an_error() {
        assert!(capture(&mut Command::new("rsk-no-such-tool")).is_err());
    }
}
