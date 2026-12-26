//! The management service: runs the fixed web operations for the unprivileged web service.
//!
//! Over the socket, one connection carries one `AdminRequest` as a line of JSON and gets one
//! `Job` back as a line of JSON, after which the service closes it. A caller that is not the
//! allowed user, or sends something else, is closed without a reply.
use rsk_core::{set_mode, AdminRequest, Job, JobState, Operation};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    panic::{catch_unwind, AssertUnwindSafe},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const MANAGE: &str = "/opt/radiusserverkit/current/scripts/manage.sh";
/// An operation still running after this is reported as overdue. It is never stopped: that
/// could leave packages, a release or a lab network half set up.
const LIMIT: Duration = Duration::from_secs(1800);
/// The most output kept, from the end.
const OUTPUT: usize = 64 * 1024;
/// The most of a caller's text written to the audit record.
const NAME: usize = 64;
/// Connections answered at once; the only caller sends short requests one after another.
const CONNECTIONS: usize = 4;
/// For one whole request and its reply.
const WAIT: Duration = Duration::from_secs(10);

struct Current {
    job: Job,
    started: Instant,
}

pub struct Agent {
    run: fn(&str) -> (i32, String),
    now: fn() -> Instant,
    audit: PathBuf,
    current: Arc<Mutex<Current>>,
}

impl Agent {
    pub fn new(run: fn(&str) -> (i32, String), now: fn() -> Instant, audit: PathBuf) -> Self {
        let current = Current {
            job: job(JobState::Idle, None, String::new()),
            started: now(),
        };
        Self {
            run,
            now,
            audit,
            current: Arc::new(Mutex::new(current)),
        }
    }
    /// Returns the current or last job; a refused name gets a failed job of its own.
    pub fn handle(&self, request: AdminRequest) -> Job {
        match request {
            AdminRequest::Start { action, from } => self.start(&action, &from),
            AdminRequest::Status => self.view(&lock(&self.current)),
        }
    }
    fn view(&self, current: &Current) -> Job {
        let mut job = current.job.clone();
        if job.state == JobState::Running
            && (self.now)().saturating_duration_since(current.started) > LIMIT
        {
            job.state = JobState::Overdue;
        }
        job
    }
    fn start(&self, name: &str, from: &str) -> Job {
        // The exact name of a web operation; nothing is parsed or passed on from the caller.
        let Some(action) = Operation::ALL
            .into_iter()
            .filter(|op| op.web_maintenance())
            .map(Operation::action)
            .find(|action| *action == name)
        else {
            record(&self.audit, from, name, "rejected");
            return job(JobState::Failed, None, "Unsupported operation".into());
        };
        let mut current = lock(&self.current);
        if current.job.state == JobState::Running {
            record(&self.audit, from, action, "busy");
            return self.view(&current);
        }
        // Written first: a restart or a hang must still leave a record.
        record(&self.audit, from, action, "started");
        current.job = job(JobState::Running, Some(action), String::new());
        current.started = (self.now)();
        let (run, shared) = (self.run, self.current.clone());
        let (audit, caller) = (self.audit.clone(), from.to_owned());
        let worker = thread::Builder::new().spawn(move || {
            let result = catch_unwind(AssertUnwindSafe(|| run(action)));
            let (code, output) = match result {
                Ok((code, output)) => (Some(code), output),
                Err(_) => (None, "The operation stopped unexpectedly".into()),
            };
            let (state, name) = if code == Some(0) {
                (JobState::Done, "done")
            } else {
                (JobState::Failed, "failed")
            };
            let exit = code.map_or(String::new(), |code| format!(" exit={code}"));
            // Written before the result is published: whoever sees it finds the record.
            record(&audit, &caller, action, &format!("{name}{exit}"));
            let mut current = lock(&shared);
            current.job = Job {
                exit_code: code,
                ..job(state, Some(action), output)
            };
        });
        if let Err(error) = worker {
            record(&self.audit, from, action, "failed");
            current.job = job(JobState::Failed, Some(action), error.to_string());
        }
        self.view(&current)
    }
}

fn job(state: JobState, action: Option<&str>, output: String) -> Job {
    Job {
        state,
        action: action.map(String::from),
        exit_code: None,
        output,
    }
}

/// Every change under the lock is a single assignment, so a panic leaves nothing half done.
fn lock(current: &Mutex<Current>) -> MutexGuard<'_, Current> {
    current.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One line per event: an accepted operation has one when it starts and one when it ends, a
/// refused or busy request has one. A record that cannot be written is reported, not fatal.
fn record(audit: &Path, from: &str, action: &str, result: &str) {
    // Printable ASCII without spaces: the caller's text cannot add a field or a line, or
    // change how the record is displayed.
    let field = |text: &str| -> String {
        let kept: String = text
            .chars()
            .filter(char::is_ascii_graphic)
            .take(NAME)
            .collect();
        if kept.is_empty() {
            "-".into()
        } else {
            kept
        }
    };
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs());
    let line = format!(
        "{} from={} action={} result={result}\n",
        utc(seconds),
        field(from),
        field(action)
    );
    let written = OpenOptions::new()
        .append(true)
        .create(true)
        .open(audit)
        .and_then(|mut file| file.write_all(line.as_bytes()));
    if let Err(error) = written.map_err(Into::into).and(set_mode(audit, 0o600)) {
        eprintln!("Audit record not written: {error:#}: {line}");
    }
}

/// `YYYY-MM-DDTHH:MM:SSZ`; the standard library cannot format a time.
fn utc(seconds: u64) -> String {
    let (days, time) = (seconds / 86400, seconds % 86400);
    // Days to date, counting years from March so that the leap day is the last one.
    let day = days + 719_468;
    let era = day / 146_097;
    let of_era = day % 146_097;
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let shifted = (5 * of_year + 2) / 153;
    let date = of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{date:02}T{:02}:{:02}:{:02}Z",
        time / 3600,
        time / 60 % 60,
        time % 60
    )
}

fn command(action: &str) -> Command {
    let mut cmd = Command::new("bash");
    cmd.args([MANAGE, action]).env("RSK_FROM_WEB", "1");
    cmd
}

/// The real `run` of the service.
#[cfg(target_os = "linux")]
fn manage(action: &str) -> (i32, String) {
    capture(&mut command(action))
}

/// Runs to the end, however long. The output goes to an unnamed file, not a pipe: a pipe would
/// end the operation at its next write if this service were stopped meanwhile.
fn capture(cmd: &mut Command) -> (i32, String) {
    run_into_file(cmd).unwrap_or_else(|error| (1, format!("Failed to run: {error}")))
}

fn run_into_file(cmd: &mut Command) -> std::io::Result<(i32, String)> {
    let path = std::env::temp_dir().join(format!("rsk-job-{}", rsk_core::random_hex(16)));
    let mut options = OpenOptions::new();
    options.read(true).append(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&path)?;
    // Removed at once: the handles keep the content, and nothing is left behind.
    fs::remove_file(&path)?;
    let status = cmd
        .stdin(Stdio::null())
        .stdout(file.try_clone()?)
        .stderr(file.try_clone()?)
        .status()?;
    let length = file.seek(SeekFrom::End(0))?;
    file.seek(SeekFrom::Start(length.saturating_sub(OUTPUT as u64)))?;
    let mut tail = Vec::new();
    // Bounded: something the operation left running may still be writing.
    file.take(OUTPUT as u64).read_to_end(&mut tail)?;
    Ok((
        status.code().unwrap_or(1),
        String::from_utf8_lossy(&tail).into_owned(),
    ))
}

/// A stream whose reads and writes can be given a time limit.
trait Connection: Read + Write + Send + 'static {
    fn limit(&self, time: Duration) -> std::io::Result<()>;
}
#[cfg(test)]
impl Connection for std::net::TcpStream {
    fn limit(&self, time: Duration) -> std::io::Result<()> {
        self.set_read_timeout(Some(time))?;
        self.set_write_timeout(Some(time))
    }
}

/// A connection with one deadline for everything on it: a stream's own limit is per read, which
/// a caller sending byte by byte never reaches.
struct Timed<C> {
    stream: C,
    end: Instant,
}

impl<C: Connection> Timed<C> {
    fn limited(&mut self) -> std::io::Result<&mut C> {
        let left = self.end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        self.stream.limit(left)?;
        Ok(&mut self.stream)
    }
}
impl<C: Connection> Read for Timed<C> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.limited()?.read(buffer)
    }
}
impl<C: Connection> Write for Timed<C> {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.limited()?.write(buffer)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.stream.flush()
    }
}

/// Answers each connection on its own thread, so that a slow caller does not hold up the
/// others. At most `cap` are open at once; one more is closed straight away.
fn serve_each<C: Connection>(
    incoming: impl Iterator<Item = std::io::Result<C>>,
    cap: usize,
    deadline: Duration,
    answer: impl Fn(&mut Timed<C>) -> anyhow::Result<()> + Send + Sync + 'static,
) {
    let answer = Arc::new(answer);
    // Each thread holds a clone until it ends, so the count is the number open.
    let open = Arc::new(());
    for stream in incoming {
        let served = stream.and_then(|stream| {
            if Arc::strong_count(&open) > cap {
                return Ok(());
            }
            let (answer, place) = (answer.clone(), open.clone());
            let mut timed = Timed {
                stream,
                end: Instant::now() + deadline,
            };
            thread::Builder::new()
                .spawn(move || {
                    let _place = place;
                    if let Err(error) = answer(&mut timed) {
                        eprintln!("Request not answered: {error:#}");
                    }
                })
                .map(drop)
        });
        if let Err(error) = served {
            eprintln!("Connection not accepted: {error}");
            thread::sleep(Duration::from_secs(1));
        }
    }
}

/// The uid and gid of the `/etc/passwd` entry with this name or uid.
fn account(passwd: &str, key: &str) -> Option<(u32, u32)> {
    passwd.lines().find_map(|line| {
        let mut fields = line.split(':');
        let (name, uid) = (fields.next()?, fields.nth(1)?);
        let gid = fields.next()?;
        (name == key || uid == key).then_some((uid.parse().ok()?, gid.parse().ok()?))
    })
}

#[cfg(target_os = "linux")]
pub use socket::serve;

#[cfg(target_os = "linux")]
pub mod socket {
    use super::*;
    use anyhow::{Context, Result};
    use std::{
        io::{BufRead, BufReader},
        os::{
            fd::AsRawFd,
            unix::{
                fs::chown,
                net::{UnixListener, UnixStream},
            },
        },
    };

    const AUDIT: &str = "/var/log/radiusserverkit-admin.log";
    /// A request is far smaller.
    const REQUEST: u64 = 4096;

    impl Connection for UnixStream {
        fn limit(&self, time: Duration) -> std::io::Result<()> {
            self.set_read_timeout(Some(time))?;
            self.set_write_timeout(Some(time))
        }
    }

    /// How `listen` sets the socket's group.
    pub fn change_owner(path: &Path, uid: Option<u32>, gid: Option<u32>) -> std::io::Result<()> {
        chown(path, uid, gid)
    }

    /// The uid of a local account, for the service's caller.
    pub fn uid_of(name: &str) -> Result<u32> {
        let passwd = fs::read_to_string("/etc/passwd")?;
        let (uid, _) = account(&passwd, name).context("No such account")?;
        Ok(uid)
    }

    /// Serves the socket until the process is stopped.
    pub fn serve(socket: &Path, allowed_uid: u32) -> Result<()> {
        let passwd = fs::read_to_string("/etc/passwd")?;
        let listener = listen(socket, &passwd, allowed_uid, change_owner)?;
        let agent = Arc::new(Agent::new(manage, Instant::now, AUDIT.into()));
        accept(listener, allowed_uid, agent);
        Ok(())
    }

    /// A socket that only its owner and the allowed user's group can open.
    pub fn listen(
        path: &Path,
        passwd: &str,
        allowed_uid: u32,
        change: fn(&Path, Option<u32>, Option<u32>) -> std::io::Result<()>,
    ) -> Result<UnixListener> {
        let (_, gid) = account(passwd, &allowed_uid.to_string()).context("No such account")?;
        // Left behind by a service that was stopped.
        match fs::remove_file(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
        let listener = UnixListener::bind(path).context("Cannot open the management socket")?;
        change(path, None, Some(gid))?;
        set_mode(path, 0o660)?;
        Ok(listener)
    }

    pub fn accept(listener: UnixListener, allowed_uid: u32, agent: Arc<Agent>) {
        serve_each(listener.incoming(), CONNECTIONS, WAIT, move |stream| {
            answer(stream, allowed_uid, &agent)
        });
    }

    fn answer(stream: &mut Timed<UnixStream>, allowed_uid: u32, agent: &Agent) -> Result<()> {
        // The file permissions already limit who connects; this does not depend on them.
        if peer_uid(&stream.stream)? != allowed_uid {
            anyhow::bail!("Caller is not the web service");
        }
        let mut line = String::new();
        BufReader::new((&mut *stream).take(REQUEST)).read_line(&mut line)?;
        let request: AdminRequest = serde_json::from_str(&line).context("Unknown request")?;
        let mut reply = serde_json::to_vec(&agent.handle(request))?;
        reply.push(b'\n');
        stream.write_all(&reply)?;
        Ok(())
    }

    /// The user on the other end, as the kernel recorded it at connection time.
    fn peer_uid(stream: &UnixStream) -> std::io::Result<u32> {
        let mut peer = libc::ucred {
            pid: 0,
            uid: 0,
            gid: 0,
        };
        let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: the descriptor is open, and `peer` and `length` describe a writable `ucred`.
        let result = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                std::ptr::from_mut(&mut peer).cast(),
                &mut length,
            )
        };
        if result != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(peer.uid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsk_core::testing::{shell, TempDir};
    use std::{
        cell::Cell,
        fs,
        sync::{
            atomic::{AtomicUsize, Ordering},
            Mutex, OnceLock,
        },
        thread,
        time::Duration,
    };

    thread_local!(static ELAPSED: Cell<u64> = const { Cell::new(0) });
    fn now() -> Instant {
        static START: OnceLock<Instant> = OnceLock::new();
        *START.get_or_init(Instant::now) + Duration::from_secs(ELAPSED.get())
    }
    fn agent(dir: &TempDir, run: fn(&str) -> (i32, String)) -> Agent {
        Agent::new(run, now, dir.path().join("audit"))
    }
    fn start(action: &str, from: &str) -> AdminRequest {
        AdminRequest::Start {
            action: action.into(),
            from: from.into(),
        }
    }
    fn finished(agent: &Agent) -> Job {
        for _ in 0..1000 {
            let job = agent.handle(AdminRequest::Status);
            if !matches!(job.state, JobState::Running | JobState::Overdue) {
                return job;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("the operation did not finish");
    }
    fn audit(dir: &TempDir) -> Vec<String> {
        let text = fs::read_to_string(dir.path().join("audit")).unwrap_or_default();
        text.lines().map(String::from).collect()
    }

    #[test]
    fn a_name_outside_the_web_list_is_refused_and_runs_nothing() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn run(_: &str) -> (i32, String) {
            CALLS.fetch_add(1, Ordering::SeqCst);
            (0, String::new())
        }
        let dir = TempDir::new().unwrap();
        let agent = agent(&dir, run);
        for name in ["uninstall", "repair; id", "lab_setup", "deploy", ""] {
            let job = agent.handle(start(name, "192.0.2.7"));
            assert_eq!(job.state, JobState::Failed, "{name}");
        }
        assert_eq!(agent.handle(AdminRequest::Status).state, JobState::Idle);
        assert_eq!(CALLS.load(Ordering::SeqCst), 0);
        let lines = audit(&dir);
        assert_eq!(lines.len(), 5);
        assert!(lines.iter().all(|line| line.ends_with("result=rejected")));
    }
    #[test]
    fn a_finished_operation_keeps_its_result() {
        fn run(action: &str) -> (i32, String) {
            (
                if action == "test" { 2 } else { 0 },
                format!("ran {action}"),
            )
        }
        let dir = TempDir::new().unwrap();
        let agent = agent(&dir, run);
        assert_eq!(agent.handle(AdminRequest::Status).state, JobState::Idle);
        for (action, state, code) in [("repair", JobState::Done, 0), ("test", JobState::Failed, 2)]
        {
            agent.handle(start(action, "192.0.2.7"));
            let expected = Job {
                state,
                action: Some(action.into()),
                exit_code: Some(code),
                output: format!("ran {action}"),
            };
            assert_eq!(finished(&agent), expected);
            assert_eq!(agent.handle(AdminRequest::Status), expected, "kept");
        }
    }
    #[test]
    fn only_one_operation_runs_and_a_long_one_is_marked_overdue_not_stopped() {
        static GATE: Mutex<()> = Mutex::new(());
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn run(_: &str) -> (i32, String) {
            CALLS.fetch_add(1, Ordering::SeqCst);
            drop(GATE.lock());
            (0, "done".into())
        }
        let dir = TempDir::new().unwrap();
        let agent = agent(&dir, run);
        let gate = GATE.lock().unwrap();
        let running = agent.handle(start("repair", "a"));
        assert_eq!(running.state, JobState::Running);
        assert_eq!(running.action.as_deref(), Some("repair"));
        // Already recorded: a restart or a hang from here on leaves a trace.
        let lines = audit(&dir);
        assert!(
            lines.len() == 1 && lines[0].ends_with("from=a action=repair result=started"),
            "{lines:?}"
        );
        assert_eq!(agent.handle(start("test", "b")), running);
        ELAPSED.set(1800);
        assert_eq!(agent.handle(AdminRequest::Status).state, JobState::Running);
        ELAPSED.set(1801);
        assert_eq!(agent.handle(AdminRequest::Status).state, JobState::Overdue);
        let refused = agent.handle(start("rollback", "c"));
        assert_eq!(refused.state, JobState::Overdue);
        assert_eq!(refused.action.as_deref(), Some("repair"));
        drop(gate);
        let job = finished(&agent);
        assert_eq!((job.state, job.output.as_str()), (JobState::Done, "done"));
        assert_eq!(CALLS.load(Ordering::SeqCst), 1);
        let lines = audit(&dir);
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert!(lines[0].ends_with("from=a action=repair result=started"));
        assert!(lines[1].ends_with("from=b action=test result=busy"));
        assert!(lines[2].ends_with("from=c action=rollback result=busy"));
        assert!(lines[3].ends_with("from=a action=repair result=done exit=0"));
    }
    #[test]
    fn an_operation_that_panics_does_not_keep_the_service_busy() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn run(_: &str) -> (i32, String) {
            assert!(CALLS.fetch_add(1, Ordering::SeqCst) > 0, "first run fails");
            (0, String::new())
        }
        let dir = TempDir::new().unwrap();
        let agent = agent(&dir, run);
        agent.handle(start("repair", "a"));
        let job = finished(&agent);
        assert_eq!((job.state, job.exit_code), (JobState::Failed, None));
        assert!(!job.output.is_empty());
        agent.handle(start("repair", "a"));
        assert_eq!(finished(&agent).state, JobState::Done);
        assert_eq!(audit(&dir).len(), 4);
    }
    #[test]
    fn a_caller_cannot_forge_an_audit_line() {
        fn run(_: &str) -> (i32, String) {
            (0, String::new())
        }
        let dir = TempDir::new().unwrap();
        let agent = agent(&dir, run);
        agent.handle(start(
            "x\nresult=done\u{202e}\u{e9}\u{200b}",
            "192.0.2.7\r\n2000-01-01T00:00:00Z from=me\u{2028}",
        ));
        agent.handle(start("test", &"9".repeat(500)));
        finished(&agent);
        let lines = audit(&dir);
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(lines[0].contains(
            " from=192.0.2.72000-01-01T00:00:00Zfrom=me action=xresult=done result=rejected"
        ));
        assert!(lines[1].len() < 150, "{}", lines[1]);
        assert!(lines.iter().all(|line| line.is_ascii()), "{lines:?}");
        // Each line starts with the time it was written.
        assert!(lines.iter().all(|line| line.as_bytes()[10] == b'T'));
    }
    #[test]
    fn an_account_is_found_by_name_or_uid() {
        let passwd = "root:x:0:0:root:/root:/bin/bash\nrskweb:x:998:997::/var:/bin/false\n";
        assert_eq!(account(passwd, "rskweb"), Some((998, 997)));
        assert_eq!(account(passwd, "998"), Some((998, 997)));
        assert_eq!(account(passwd, "rsk"), None);
        assert_eq!(account("broken line\n", "broken line"), None);
    }
    #[test]
    fn times_are_written_in_utc() {
        assert_eq!(utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc(951_827_696), "2000-02-29T12:34:56Z");
        assert_eq!(utc(1_767_225_599), "2025-12-31T23:59:59Z");
    }
    #[test]
    fn an_operation_is_run_by_the_installed_manage_script() {
        let cmd = command("repair");
        assert_eq!(cmd.get_program(), "bash");
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(
            args,
            ["/opt/radiusserverkit/current/scripts/manage.sh", "repair"]
        );
        let envs: Vec<_> = cmd.get_envs().collect();
        assert_eq!(envs, [("RSK_FROM_WEB".as_ref(), Some("1".as_ref()))]);
    }
    #[test]
    fn output_and_errors_are_captured_with_the_exit_code() {
        let mut cmd = shell(
            "echo out& echo err 1>&2& exit 3",
            "echo out; echo err >&2; exit 3",
        );
        let (code, output) = capture(&mut cmd);
        assert_eq!(code, 3);
        assert!(output.contains("out") && output.contains("err"), "{output}");
        let (code, output) = capture(&mut Command::new("rsk-no-such-program"));
        assert_ne!(code, 0);
        assert!(!output.is_empty());
    }
    #[test]
    fn only_the_end_of_a_long_output_is_kept() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("long");
        fs::write(&file, format!("{}the end", "x".repeat(OUTPUT))).unwrap();
        let mut cmd = shell("type long", "cat long");
        cmd.current_dir(dir.path());
        let (_, output) = capture(&mut cmd);
        assert_eq!(output.len(), OUTPUT);
        assert!(output.ends_with("the end"));
    }
    /// A pipe would end the operation when this service stops and it next writes.
    #[cfg(unix)]
    #[test]
    fn an_operation_does_not_write_into_a_pipe() {
        let mut cmd = shell("", "test ! -p /dev/stdout && test ! -p /dev/stderr");
        assert_eq!(capture(&mut cmd).0, 0);
    }

    mod connections {
        use super::*;
        use std::{
            io::{BufRead, BufReader, Read, Write},
            net::{SocketAddr, TcpListener, TcpStream},
            sync::mpsc::{channel, Receiver},
        };

        /// Echoes one line, and reports how each connection ended.
        fn echo(cap: usize, deadline: Duration) -> (SocketAddr, Receiver<bool>) {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let (send, ended) = channel();
            let send = Mutex::new(send);
            thread::spawn(move || {
                serve_each(listener.incoming(), cap, deadline, move |stream| {
                    let mut line = String::new();
                    let read = BufReader::new(&mut *stream).read_line(&mut line);
                    let _ = send.lock().unwrap().send(read.is_ok());
                    read?;
                    stream.write_all(line.as_bytes())?;
                    Ok(())
                })
            });
            (address, ended)
        }
        fn connect(address: SocketAddr) -> TcpStream {
            let stream = TcpStream::connect(address).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(20)))
                .unwrap();
            stream
        }
        /// Sends a line and returns what comes back; empty when the service closed instead.
        fn ask(mut stream: TcpStream) -> String {
            let _ = stream.write_all(b"hello\n");
            let mut reply = String::new();
            let _ = stream.read_to_string(&mut reply);
            reply
        }

        #[test]
        fn a_request_has_one_deadline_however_slowly_it_arrives() {
            let (address, ended) = echo(2, Duration::from_millis(500));
            let mut slow = connect(address);
            let start = Instant::now();
            // Each byte comes well within the limit; the request as a whole does not.
            while start.elapsed() < Duration::from_secs(4) && slow.write_all(b"x").is_ok() {
                thread::sleep(Duration::from_millis(100));
                if let Ok(read) = ended.try_recv() {
                    assert!(!read, "the request was never completed");
                    assert!(start.elapsed() < Duration::from_secs(3));
                    return;
                }
            }
            panic!("a slow request was not cut off");
        }
        #[test]
        fn a_stalled_client_does_not_block_another() {
            let (address, _ended) = echo(2, Duration::from_secs(30));
            let _stalled = connect(address);
            let start = Instant::now();
            assert_eq!(ask(connect(address)), "hello\n");
            assert!(start.elapsed() < Duration::from_secs(5));
        }
        #[test]
        fn connections_beyond_the_limit_are_closed_until_one_is_free() {
            let (address, ended) = echo(2, Duration::from_secs(30));
            let stalled = [connect(address), connect(address)];
            let start = Instant::now();
            assert_eq!(ask(connect(address)), "");
            assert!(start.elapsed() < Duration::from_secs(5), "closed at once");
            drop(stalled);
            for _ in 0..2 {
                ended.recv_timeout(Duration::from_secs(5)).unwrap();
            }
            // The place is freed just after the connection ends.
            let served = (0..100).any(|_| {
                thread::sleep(Duration::from_millis(20));
                ask(connect(address)) == "hello\n"
            });
            assert!(served);
        }
    }

    #[cfg(target_os = "linux")]
    mod over_the_socket {
        use super::*;
        use std::{
            io::{Read, Write},
            os::unix::{fs::PermissionsExt, net::UnixStream},
            path::{Path, PathBuf},
            sync::Arc,
        };

        fn uid() -> u32 {
            // SAFETY: getuid has no preconditions.
            unsafe { libc::getuid() }
        }
        fn gid() -> u32 {
            // SAFETY: getgid has no preconditions.
            unsafe { libc::getgid() }
        }
        /// An account file with only the user running the tests.
        fn own_account() -> String {
            format!("tester:x:{}:{}::/:/bin/false\n", uid(), gid())
        }
        fn listening(path: &Path) -> std::os::unix::net::UnixListener {
            socket::listen(path, &own_account(), uid(), socket::change_owner).unwrap()
        }
        fn served(dir: &TempDir, allowed: u32, run: fn(&str) -> (i32, String)) -> Arc<Agent> {
            let path = dir.path().join("admin.sock");
            let listener = listening(&path);
            let agent = Arc::new(agent(dir, run));
            let shared = agent.clone();
            thread::spawn(move || socket::accept(listener, allowed, shared));
            agent
        }
        fn exchange(path: &Path, request: &str) -> String {
            let mut stream = UnixStream::connect(path).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(20)))
                .unwrap();
            // A refused caller is closed at once, so writing and reading may fail.
            let _ = stream.write_all(request.as_bytes());
            let mut reply = String::new();
            let _ = stream.read_to_string(&mut reply);
            reply
        }

        #[test]
        fn one_request_gets_one_reply() {
            fn run(_: &str) -> (i32, String) {
                (0, "ok".into())
            }
            let dir = TempDir::new().unwrap();
            let agent = served(&dir, uid(), run);
            let path = dir.path().join("admin.sock");
            let reply = exchange(
                &path,
                "{\"start\":{\"action\":\"repair\",\"from\":\"192.0.2.7\"}}\n",
            );
            let job: Job = serde_json::from_str(&reply).unwrap();
            assert_eq!(job.action.as_deref(), Some("repair"));
            finished(&agent);
            let job: Job = serde_json::from_str(&exchange(&path, "\"status\"\n")).unwrap();
            assert_eq!((job.state, job.output.as_str()), (JobState::Done, "ok"));
            assert_eq!(exchange(&path, "nonsense\n"), "");
        }
        #[test]
        fn another_user_is_disconnected_and_runs_nothing() {
            static CALLS: AtomicUsize = AtomicUsize::new(0);
            fn run(_: &str) -> (i32, String) {
                CALLS.fetch_add(1, Ordering::SeqCst);
                (0, String::new())
            }
            let dir = TempDir::new().unwrap();
            let agent = served(&dir, uid() + 1, run);
            let reply = exchange(
                &dir.path().join("admin.sock"),
                "{\"start\":{\"action\":\"repair\",\"from\":\"a\"}}\n",
            );
            assert_eq!(reply, "");
            assert_eq!(agent.handle(AdminRequest::Status).state, JobState::Idle);
            assert_eq!(CALLS.load(Ordering::SeqCst), 0);
        }
        #[test]
        fn the_socket_is_for_its_owner_and_group() {
            let dir = TempDir::new().unwrap();
            let path = dir.path().join("admin.sock");
            // What a stopped service left behind is replaced.
            fs::write(&path, "stale").unwrap();
            let _listener = listening(&path);
            let meta = fs::metadata(&path).unwrap();
            assert_eq!(meta.permissions().mode() & 0o777, 0o660);
        }
        /// Changing to another group needs root, so the request for it is observed instead.
        #[test]
        fn the_socket_is_given_to_the_web_accounts_group() {
            type Change = (PathBuf, Option<u32>, Option<u32>);
            static ASKED: Mutex<Vec<Change>> = Mutex::new(Vec::new());
            fn note(path: &Path, uid: Option<u32>, gid: Option<u32>) -> std::io::Result<()> {
                ASKED.lock().unwrap().push((path.into(), uid, gid));
                Ok(())
            }
            let passwd = "root:x:0:0::/:/bin/sh\nrskweb:x:998:997::/:/bin/false\n";
            let (web, _) = account(passwd, "rskweb").unwrap();
            let dir = TempDir::new().unwrap();
            let path = dir.path().join("admin.sock");
            let _listener = socket::listen(&path, passwd, web, note).unwrap();
            assert_eq!(*ASKED.lock().unwrap(), [(path, None, Some(997))]);
        }
    }
}
