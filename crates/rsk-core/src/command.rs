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
