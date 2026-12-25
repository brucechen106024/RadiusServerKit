//! Child processes that must not hang forever.

use crate::Outcome;
use anyhow::{anyhow, bail, Context, Result};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    sync::mpsc::{channel, Receiver},
    thread,
    time::{Duration, Instant},
};

fn drain(mut stream: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
    let (send, receive) = channel();
    thread::spawn(move || {
        let mut data = Vec::new();
        let _ = stream.read_to_end(&mut data);
        let _ = send.send(data);
    });
    receive
}

/// Like capture_input, but kills the child and fails once `limit` has passed.
pub fn capture_deadline(cmd: &mut Command, input: &[u8], limit: Duration) -> Result<Outcome> {
    let end = Instant::now() + limit;
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Failed to start external tool")?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| anyhow!("stdin unavailable"))?;
    let stdout = drain(
        child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("stdout unavailable"))?,
    );
    let stderr = drain(
        child
            .stderr
            .take()
            .ok_or_else(|| anyhow!("stderr unavailable"))?,
    );
    // The input is at most a password line, far below the pipe buffer. A child that exits without
    // reading it is reported through its exit status.
    let _ = stdin.write_all(input);
    drop(stdin);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= end {
            let _ = child.kill();
            let _ = child.wait();
            bail!("Operation timed out; remote state unknown");
        }
        thread::sleep(Duration::from_millis(50));
    };
    let read = |stream: Receiver<Vec<u8>>| {
        stream
            .recv_timeout(end.saturating_duration_since(Instant::now()))
            .map(|data| String::from_utf8_lossy(&data).into_owned())
            .map_err(|_| anyhow!("Operation timed out; remote state unknown"))
    };
    Ok(Outcome {
        exit_code: status.code().unwrap_or(1),
        stdout: read(stdout)?,
        stderr: read(stderr)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::shell;
    use std::time::Instant;

    #[test]
    fn output_is_returned_when_the_child_finishes_in_time() {
        let mut cmd = shell("findstr .", "cat");
        let out = capture_deadline(&mut cmd, b"hello\n", Duration::from_secs(20)).unwrap();
        assert_eq!((out.exit_code, out.stdout.trim()), (0, "hello"));
    }
    #[test]
    fn deadline_kills_a_hung_child() {
        let mut cmd = shell("ping -n 30 127.0.0.1", "sleep 30");
        let start = Instant::now();
        let error = capture_deadline(&mut cmd, b"", Duration::from_millis(200)).unwrap_err();
        assert!(start.elapsed() < Duration::from_secs(5));
        let text = error.to_string();
        assert!(
            text.contains("timed out") && text.contains("remote state unknown"),
            "{text}"
        );
    }
    #[test]
    fn a_timed_out_child_does_not_go_on_working() {
        let dir = crate::testing::TempDir::new().unwrap();
        let mut cmd = shell(
            "echo up> started & ping -n 5 127.0.0.1 >nul & echo late> marker",
            "echo up > started; sleep 4; echo late > marker",
        );
        cmd.current_dir(dir.path());
        let error = capture_deadline(&mut cmd, b"", Duration::from_millis(1500)).unwrap_err();
        assert!(error.to_string().contains("timed out"), "{error}");
        assert!(dir.path().join("started").exists(), "child never ran");
        std::thread::sleep(Duration::from_secs(6));
        assert!(
            !dir.path().join("marker").exists(),
            "child outlived the deadline"
        );
    }
}
