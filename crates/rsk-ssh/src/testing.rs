//! A stand-in for a remote host, shared by the crates' tests. Built only with `test-support`.

use crate::Remote;
use anyhow::{Context, Result};
use rsk_core::{sha256_file, testing::TempDir, Outcome, SudoAuth};
use std::{cell::RefCell, collections::BTreeMap, fs, path::Path};

pub const STAGE: &str = "/tmp/rsk-stage.abcd1234";

/// Records every call. It answers like an Ubuntu x86_64 host unless told otherwise.
#[derive(Default)]
pub struct FakeRemote {
    calls: RefCell<Vec<String>>,
    replies: RefCell<Vec<(String, i32, String)>>,
    failures: RefCell<Vec<(String, String)>>,
    /// Remote files by path.
    pub files: RefCell<BTreeMap<String, Vec<u8>>>,
}
impl FakeRemote {
    pub fn new() -> Self {
        Self::default()
    }
    /// Answers every command starting with `prefix` with this exit code and output.
    pub fn reply(&self, prefix: &str, exit_code: i32, stdout: &str) {
        let reply = (prefix.into(), exit_code, stdout.into());
        self.replies.borrow_mut().push(reply);
    }
    /// Fails every command starting with `prefix`, as an expired or refused run does.
    pub fn fail(&self, prefix: &str, message: &str) {
        let failure = (prefix.into(), message.into());
        self.failures.borrow_mut().push(failure);
    }
    pub fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }
    /// Whether any call starts with `prefix`.
    pub fn called(&self, prefix: &str) -> bool {
        self.calls().iter().any(|call| call.starts_with(prefix))
    }
    fn answer(&self, command: &str) -> Result<Outcome> {
        let reply = |exit_code, stdout: String| Outcome {
            exit_code,
            stdout,
            stderr: String::new(),
        };
        for (prefix, message) in self.failures.borrow().iter() {
            if command.starts_with(prefix) {
                anyhow::bail!("{message}");
            }
        }
        for (prefix, code, stdout) in self.replies.borrow().iter() {
            if command.starts_with(prefix) {
                return Ok(reply(*code, stdout.clone()));
            }
        }
        Ok(match command.split(' ').next().unwrap_or("") {
            "mktemp" => reply(0, format!("{STAGE}\n")),
            "uname" => reply(0, "x86_64\n".into()),
            "sha256sum" => {
                let path = command.split(' ').next_back().unwrap_or("");
                let files = self.files.borrow();
                let content = files.get(path).context("no such remote file")?;
                let dir = TempDir::new()?;
                let copy = dir.path().join("file");
                fs::write(&copy, content)?;
                reply(0, format!("{}  {path}\n", sha256_file(&copy)?))
            }
            _ => reply(0, String::new()),
        })
    }
}
impl Remote for FakeRemote {
    fn exec(&self, args: &[&str], sudo: bool) -> Result<Outcome> {
        let command = args.join(" ");
        let prefix = if sudo { "sudo -n " } else { "" };
        self.calls.borrow_mut().push(format!("{prefix}{command}"));
        self.answer(&command)
    }
    fn exec_sudo(&self, args: &[&str], _: &SudoAuth, remote_timeout: bool) -> Result<Outcome> {
        let command = args.join(" ");
        let timeout = if remote_timeout { "timeout " } else { "" };
        self.calls
            .borrow_mut()
            .push(format!("sudo {timeout}{command}"));
        self.answer(&command)
    }
    fn exec_slow(&self, args: &[&str]) -> Result<Outcome> {
        let command = args.join(" ");
        self.calls.borrow_mut().push(format!("slow {command}"));
        self.answer(&command)
    }
    fn upload(&self, local: &Path, remote: &str) -> Result<()> {
        self.calls.borrow_mut().push(format!("upload {remote}"));
        self.files
            .borrow_mut()
            .insert(remote.into(), fs::read(local)?);
        Ok(())
    }
    fn download(&self, remote: &str, local: &Path) -> Result<()> {
        self.calls.borrow_mut().push(format!("download {remote}"));
        let files = self.files.borrow();
        fs::write(local, files.get(remote).context("no such remote file")?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fake_records_calls_and_answers_what_it_was_told() {
        let remote = FakeRemote::new();
        remote.reply("id", 3, "nobody");
        assert_eq!(remote.exec(&["id"], true).unwrap().exit_code, 3);
        assert_eq!(
            remote.exec(&["uname", "-m"], false).unwrap().stdout,
            "x86_64\n"
        );
        assert_eq!(remote.calls(), ["sudo -n id", "uname -m"]);
    }
}
