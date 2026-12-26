//! The web API: the read-only routes, and in general mode the password check and the jobs.
use crate::auth::{Guard, Verdict};
use anyhow::Result;
use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, Request, State},
    http::{header, HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::get,
    Json, Router,
};
use rsk_core::{AdminRequest, Job, Mode, Operation};
use serde::Deserialize;
use serde_json::json;
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    sync::Arc,
    time::Duration,
};

/// Where `rsk-admin` listens (`apps/rsk-helper/src/admin.rs`).
#[cfg(unix)]
const SOCKET: &str = "/run/radiusserverkit/admin.sock";
#[cfg_attr(not(unix), allow(dead_code))]
/// Far more than a job with all the output the service keeps, even escaped as JSON.
const REPLY: u64 = 1 << 20;
/// The most of a caller's address that is passed on; an address is shorter.
const ADDRESS: usize = 64;
/// For each read and write on the socket, and for a request waiting for its turn.
const WAIT: Duration = Duration::from_secs(10);

type Admin = fn(AdminRequest) -> Result<Job>;
/// One request at a time: the service closes connections beyond its limit, which would look
/// like an outage.
#[derive(Clone)]
struct Service {
    turn: Arc<tokio::sync::Mutex<Admin>>,
    /// How long a request waits for its turn.
    wait: Duration,
}

impl Service {
    fn new(admin: Admin, wait: Duration) -> Self {
        Self {
            turn: Arc::new(tokio::sync::Mutex::new(admin)),
            wait,
        }
    }
}

/// Only an absent file, or one that says `developer`, means that nginx alone checks the password.
/// Unlike `Mode::read`, anything unclear asks for it here: a wrong guess must not open the page.
pub fn server_mode(path: &Path) -> Mode {
    match std::fs::read_to_string(path) {
        Ok(text) => Mode::parse(text.trim()).unwrap_or(Mode::General),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Mode::Developer,
        Err(_) => Mode::General,
    }
}

/// One connection carries one request as a line of JSON and gets one `Job` back.
#[cfg_attr(not(unix), allow(dead_code))]
fn exchange(mut stream: impl Read + Write, request: &AdminRequest) -> Result<Job> {
    let mut line = serde_json::to_vec(request)?;
    line.push(b'\n');
    stream.write_all(&line)?;
    let mut reply = String::new();
    BufReader::new(stream.take(REPLY)).read_line(&mut reply)?;
    // Closed without a reply, or cut short, does not parse.
    Ok(serde_json::from_str(&reply)?)
}

#[cfg(unix)]
fn ask_at(socket: &Path, request: &AdminRequest) -> Result<Job> {
    let stream = std::os::unix::net::UnixStream::connect(socket)?;
    let wait = Some(WAIT);
    stream.set_read_timeout(wait)?;
    stream.set_write_timeout(wait)?;
    exchange(stream, request)
}

/// The real management service.
pub fn ask(request: AdminRequest) -> Result<Job> {
    #[cfg(unix)]
    return ask_at(Path::new(SOCKET), &request);
    #[cfg(not(unix))]
    {
        // Only so that this builds and is tested elsewhere; the product runs on Ubuntu.
        let _ = request;
        anyhow::bail!("The management service needs Ubuntu")
    }
}

pub fn router(mode: Mode, guard: Guard, admin: Admin) -> Router {
    let routes = Router::new()
        .route(
            "/",
            get(move || async move { Html(rsk_core::ui::server(mode)) }),
        )
        .route("/api/status", get(move || crate::status(mode)))
        .route("/api/reports", get(crate::reports))
        .route("/api/report/{id}", get(crate::report));
    // In developer mode nginx checks the password and the page only reads.
    if mode == Mode::Developer {
        return routes;
    }
    let service = Service::new(admin, WAIT);
    let jobs = Router::new()
        .route("/api/job", get(job_status).post(start_job))
        .layer(DefaultBodyLimit::max(4096))
        .with_state(service);
    routes
        .merge(jobs)
        // `layer`, not `route_layer`: unknown paths ask for the password too.
        .layer(middleware::from_fn_with_state(
            Arc::new(guard),
            require_password,
        ))
}

fn error(code: StatusCode, message: &str) -> Response {
    (code, Json(json!({"error": message}))).into_response()
}

fn text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

/// nginx names the caller. Without the header the request came from the server itself.
fn source(headers: &HeaderMap) -> String {
    let address = text(headers, "x-real-ip").unwrap_or("local");
    address.chars().take(ADDRESS).collect()
}

async fn require_password(
    State(guard): State<Arc<Guard>>,
    request: Request,
    next: Next,
) -> Response {
    let authorization = text(request.headers(), "authorization").map(str::to_owned);
    let from = source(request.headers());
    let check = move || guard.check(authorization.as_deref(), &from);
    match tokio::task::spawn_blocking(check).await {
        Ok(Verdict::Ok) => next.run(request).await,
        Ok(Verdict::Locked) => error(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many failed sign-ins; try again later",
        ),
        Ok(Verdict::Denied) | Err(_) => (
            [(header::WWW_AUTHENTICATE, r#"Basic realm="RadiusServerKit""#)],
            error(StatusCode::UNAUTHORIZED, "Sign-in required"),
        )
            .into_response(),
    }
}

async fn relay(service: Service, request: AdminRequest) -> Response {
    // Waited for here, not on a blocking thread: a hung service must not use up that pool.
    let answer = match tokio::time::timeout(service.wait, service.turn.lock_owned()).await {
        Ok(admin) => tokio::task::spawn_blocking(move || admin(request))
            .await
            .map_err(anyhow::Error::from)
            .and_then(|answer| answer),
        Err(_) => Err(anyhow::anyhow!("still busy with an earlier request")),
    };
    match answer {
        Ok(job) => Json(job).into_response(),
        Err(cause) => {
            eprintln!("Management service: {cause:#}");
            error(
                StatusCode::SERVICE_UNAVAILABLE,
                "Management service unavailable",
            )
        }
    }
}

async fn job_status(State(service): State<Service>) -> Response {
    relay(service, AdminRequest::Status).await
}

/// A browser sends another site's form with the saved password, but it cannot add a header of
/// its own, and it names the site in `Origin`.
fn same_origin(headers: &HeaderMap) -> bool {
    let origin = text(headers, "origin").and_then(|origin| origin.strip_prefix("https://"));
    headers.contains_key("x-rsk-request") && origin.is_some() && origin == text(headers, "host")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    action: String,
    #[serde(default)]
    confirm: bool,
}

async fn start_job(
    State(service): State<Service>,
    headers: HeaderMap,
    body: Result<Json<Start>, JsonRejection>,
) -> Response {
    if !same_origin(&headers) {
        return error(StatusCode::FORBIDDEN, "Request from another origin");
    }
    let start = match body {
        Ok(Json(start)) => start,
        Err(e) if e.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            return error(StatusCode::PAYLOAD_TOO_LARGE, "Request too large")
        }
        Err(_) => return error(StatusCode::BAD_REQUEST, "Invalid request"),
    };
    let Some(operation) = Operation::parse_web(&start.action) else {
        return error(StatusCode::BAD_REQUEST, "Unknown action");
    };
    if !start.confirm {
        return error(StatusCode::BAD_REQUEST, "Confirmation required");
    }
    let request = AdminRequest::Start {
        action: operation.action().into(),
        from: source(&headers),
    };
    relay(service, request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::tests::{basic, write_password};
    use rsk_core::{testing::TempDir, JobState};
    use std::{
        fs,
        sync::atomic::{AtomicUsize, Ordering},
        time::Instant,
    };

    #[test]
    fn only_a_missing_file_or_developer_switches_the_password_off() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("mode");
        assert_eq!(server_mode(&file), Mode::Developer, "missing");
        // A shell writes the file, so the line ending is not part of the name.
        fs::write(&file, "developer\n").unwrap();
        assert_eq!(server_mode(&file), Mode::Developer);
        fs::write(&file, "general\n").unwrap();
        assert_eq!(server_mode(&file), Mode::General);
        for garbled in [&b"public\n"[..], b"", b"Developer", b"\xff\xfe"] {
            fs::write(&file, garbled).unwrap();
            assert_eq!(server_mode(&file), Mode::General, "{garbled:?}");
        }
        assert_eq!(server_mode(dir.path()), Mode::General, "not readable");
    }
    /// The service's end of one connection: what it is sent, and what it answers.
    struct Peer {
        sent: Vec<u8>,
        reply: std::io::Cursor<Vec<u8>>,
    }
    impl Peer {
        fn replying(reply: &str) -> Self {
            Self {
                sent: Vec::new(),
                reply: std::io::Cursor::new(reply.into()),
            }
        }
    }
    impl std::io::Read for Peer {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            self.reply.read(buffer)
        }
    }
    impl std::io::Write for Peer {
        fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
            self.sent.write(buffer)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    const IDLE: &str = r#"{"state":"idle","action":null,"exit_code":null,"output":""}"#;

    #[test]
    fn one_line_is_sent_and_one_job_is_read_back() {
        let mut peer = Peer::replying(&format!("{IDLE}\n"));
        let answer = exchange(&mut peer, &AdminRequest::Status).unwrap();
        assert_eq!(answer, job(JobState::Idle, None, String::new()));
        assert_eq!(peer.sent, b"\"status\"\n");
    }
    #[test]
    fn a_connection_closed_without_a_whole_job_is_an_error() {
        for reply in ["", "\n", "{\"state\":\"idle\"", "nonsense\n"] {
            let peer = Peer::replying(reply);
            assert!(exchange(peer, &AdminRequest::Status).is_err(), "{reply:?}");
        }
        // Far more than the output the service keeps: not read to the end.
        let endless = Peer::replying(&format!("{}{IDLE}\n", " ".repeat(2 << 20)));
        assert!(exchange(endless, &AdminRequest::Status).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn the_service_is_reached_through_its_socket() {
        use std::{
            io::{BufRead, BufReader, Write},
            os::unix::net::UnixListener,
        };
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("admin.sock");
        assert!(ask_at(&path, &AdminRequest::Status).is_err(), "no service");
        let listener = UnixListener::bind(&path).unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            assert_eq!(line, "\"status\"\n");
            writeln!(stream, "{IDLE}").unwrap();
        });
        let answer = ask_at(&path, &AdminRequest::Status).unwrap();
        assert_eq!(answer.state, JobState::Idle);
    }
    #[cfg(unix)]
    #[test]
    fn a_mode_file_without_read_permission_requires_a_password() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("mode");
        fs::write(&file, "developer\n").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0)).unwrap();
        // Root reads it anyway, and then there is nothing to check.
        if fs::read(&file).is_err() {
            assert_eq!(server_mode(&file), Mode::General);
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
    /// Answers with what it was asked, so a reply shows the request that reached it.
    const ECHO: Admin = |request| {
        Ok(match request {
            AdminRequest::Start { action, from } => job(JobState::Running, Some(&action), from),
            AdminRequest::Status => job(JobState::Idle, None, String::new()),
        })
    };
    /// For requests that must be refused before the management service hears of them. A panic
    /// would be caught by the runtime, so the answer is one no test expects.
    static REACHED: AtomicUsize = AtomicUsize::new(0);
    const UNREACHED: Admin = |_| {
        REACHED.fetch_add(1, Ordering::SeqCst);
        anyhow::bail!("must not be asked")
    };

    struct Server {
        _dir: TempDir,
        host: String,
    }
    impl Server {
        async fn start(mode: Mode, admin: Admin) -> Self {
            let dir = TempDir::new().unwrap();
            let file = dir.path().join("web.htpasswd");
            write_password(&file, "right");
            let routes = router(mode, Guard::new(file, Instant::now), admin);
            let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let host = format!("127.0.0.1:{}", socket.local_addr().unwrap().port());
            tokio::spawn(async move { axum::serve(socket, routes).await });
            Self { _dir: dir, host }
        }
        /// `headers` are complete lines; `{host}` in them stands for the server's address.
        async fn send(&self, method: &str, path: &str, headers: &str, body: &str) -> (u16, String) {
            let request = format!(
                "{method} {path} HTTP/1.1\r\nHost: {{host}}\r\n{headers}Content-Length: {}\r\n\
                 Connection: close\r\n\r\n{body}",
                body.len()
            );
            let host = self.host.clone();
            tokio::task::spawn_blocking(move || rsk_core::testing::http(&host, &request))
                .await
                .unwrap()
        }
        async fn get(&self, path: &str, headers: &str) -> (u16, String) {
            self.send("GET", path, headers, "").await
        }
        async fn post(&self, headers: &str, body: &str) -> (u16, String) {
            self.send("POST", "/api/job", headers, body).await
        }
    }

    fn login(password: &str) -> String {
        format!("Authorization: {}\r\n", basic("admin", password))
    }
    const JSON: &str = "Content-Type: application/json\r\n";
    const SAME_ORIGIN: &str = "Origin: https://{host}\r\nX-RSK-Request: 1\r\n";
    /// What the server's own page sends.
    fn page() -> String {
        format!("{}{JSON}{SAME_ORIGIN}", login("right"))
    }
    const REPAIR: &str = r#"{"action":"repair","confirm":true}"#;

    fn body_of(response: &str) -> &str {
        response.split_once("\r\n\r\n").unwrap().1
    }
    fn job_of(response: &str) -> Job {
        serde_json::from_str(body_of(response)).unwrap()
    }

    const PATHS: [&str; 6] = [
        "/",
        "/api/status",
        "/api/reports",
        "/api/report/0123456789ab",
        "/api/job",
        "/nowhere",
    ];

    #[tokio::test(flavor = "multi_thread")]
    async fn general_mode_refuses_every_path_without_the_password() {
        let server = Server::start(Mode::General, UNREACHED).await;
        for path in PATHS {
            for method in ["GET", "POST", "DELETE"] {
                let (status, response) = server.send(method, path, "", "").await;
                assert_eq!(status, 401, "{method} {path}: {response}");
                // Without it the browser never asks for the password.
                assert!(
                    response
                        .to_ascii_lowercase()
                        .contains("www-authenticate: basic "),
                    "{response}"
                );
            }
        }
        assert_eq!(REACHED.load(Ordering::SeqCst), 0);
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn general_mode_serves_the_page_and_the_job_to_a_signed_in_caller() {
        let server = Server::start(Mode::General, ECHO).await;
        let (status, page) = server.get("/", &login("right")).await;
        assert_eq!(status, 200);
        assert!(page.contains(r#"{"action":"repair"}"#));
        let (status, response) = server.get("/api/job", &login("right")).await;
        assert_eq!(status, 200, "{response}");
        assert_eq!(job_of(&response).state, JobState::Idle);
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn five_wrong_passwords_lock_the_address_nginx_reports() {
        let server = Server::start(Mode::General, ECHO).await;
        let from = |ip: &str, password: &str| format!("X-Real-IP: {ip}\r\n{}", login(password));
        for _ in 0..5 {
            let status = server.get("/", &from("192.0.2.7", "wrong")).await.0;
            assert_eq!(status, 401);
        }
        for path in PATHS {
            let status = server.get(path, &from("192.0.2.7", "right")).await.0;
            assert_eq!(status, 429, "{path}");
        }
        assert_eq!(server.get("/", &from("192.0.2.8", "right")).await.0, 200);
        // A caller on the server itself, which nginx does not name.
        assert_eq!(server.get("/", &login("right")).await.0, 200);
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn a_confirmed_operation_is_started_for_the_callers_address() {
        let server = Server::start(Mode::General, ECHO).await;
        for action in ["lab-setup", "test", "rollback", "repair"] {
            let body = format!(r#"{{"action":"{action}","confirm":true}}"#);
            let headers = format!("X-Real-IP: 192.0.2.7\r\n{}", page());
            let (status, response) = server.post(&headers, &body).await;
            assert_eq!(status, 200, "{response}");
            let expected = job(JobState::Running, Some(action), "192.0.2.7".into());
            assert_eq!(job_of(&response), expected);
        }
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn a_request_another_site_could_send_is_refused() {
        let server = Server::start(Mode::General, UNREACHED).await;
        for headers in [
            // No custom header: what a plain form on another site sends.
            "Origin: https://{host}\r\n",
            "X-RSK-Request: 1\r\n",
            "Origin: https://attacker.example\r\nX-RSK-Request: 1\r\n",
            "Origin: http://{host}\r\nX-RSK-Request: 1\r\n",
            "Origin: null\r\nX-RSK-Request: 1\r\n",
            "Origin: https://{host}.attacker.example\r\nX-RSK-Request: 1\r\n",
        ] {
            let headers = format!("{}{JSON}{headers}", login("right"));
            let (status, response) = server.post(&headers, REPAIR).await;
            assert_eq!(status, 403, "{headers}: {response}");
        }
        assert_eq!(REACHED.load(Ordering::SeqCst), 0);
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn an_unconfirmed_unknown_or_unreadable_request_is_refused() {
        let server = Server::start(Mode::General, UNREACHED).await;
        for body in [
            r#"{"action":"repair","confirm":false}"#,
            r#"{"action":"repair"}"#,
            r#"{"action":"uninstall","confirm":true}"#,
            r#"{"action":"lab_setup","confirm":true}"#,
            r#"{"action":"repair; id","confirm":true}"#,
            r#"{"action":"repair","confirm":true,"args":"--force"}"#,
            "nonsense",
        ] {
            let (status, response) = server.post(&page(), body).await;
            assert_eq!(status, 400, "{body}: {response}");
        }
        let form = format!("{}{SAME_ORIGIN}", login("right"));
        assert_eq!(server.post(&form, REPAIR).await.0, 400, "not sent as JSON");
        let long = format!(r#"{{"action":"{}","confirm":true}}"#, "a".repeat(5000));
        assert_eq!(server.post(&page(), &long).await.0, 413);
        assert_eq!(REACHED.load(Ordering::SeqCst), 0);
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn an_unreachable_management_service_is_unavailable() {
        fn down(_: AdminRequest) -> Result<Job> {
            anyhow::bail!("SECRETMARK: no socket")
        }
        let server = Server::start(Mode::General, down).await;
        for (status, response) in [
            server.get("/api/job", &login("right")).await,
            server.post(&page(), REPAIR).await,
        ] {
            assert_eq!(status, 503, "{response}");
            assert!(!response.contains("SECRETMARK"), "{response}");
        }
    }
    /// The service closes connections beyond its limit, which would look like an outage.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_management_service_is_asked_one_request_at_a_time() {
        static OPEN: AtomicUsize = AtomicUsize::new(0);
        static MOST: AtomicUsize = AtomicUsize::new(0);
        fn slow(request: AdminRequest) -> Result<Job> {
            MOST.fetch_max(OPEN.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(50));
            OPEN.fetch_sub(1, Ordering::SeqCst);
            ECHO(request)
        }
        let server = std::sync::Arc::new(Server::start(Mode::General, slow).await);
        let callers: Vec<_> = (0..8)
            .map(|_| {
                let server = server.clone();
                tokio::spawn(async move { server.get("/api/job", &login("right")).await.0 })
            })
            .collect();
        for caller in callers {
            assert_eq!(caller.await.unwrap(), 200);
        }
        assert_eq!(MOST.load(Ordering::SeqCst), 1);
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn the_status_describes_how_the_page_is_reached_in_each_mode() {
        let status = |mode| async move {
            let server = Server::start(mode, ECHO).await;
            let (code, response) = server.get("/api/status", &login("right")).await;
            assert_eq!(code, 200, "{response}");
            serde_json::from_str::<serde_json::Value>(body_of(&response)).unwrap()
        };
        let developer = status(Mode::Developer).await;
        assert_eq!(developer["mode"], "loopback / authenticated HTTPS tunnel");
        assert_eq!(
            developer["limitations"][0],
            "Read-only management API in this alpha"
        );
        assert!(developer.get("lab_ready").is_none(), "{developer}");

        let general = status(Mode::General).await;
        let text = format!("{} {}", general["mode"], general["limitations"]);
        for stale in ["loopback", "tunnel", "Read-only"] {
            assert!(!text.contains(stale), "{text}");
        }
        assert_eq!(general["mode"], "LAN HTTPS / password sign-in");
        // Decides whether the page offers the test.
        assert!(general["lab_ready"].is_boolean(), "{general}");
    }
    /// A hung management service must not collect waiting requests without end.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_request_that_cannot_get_its_turn_is_unavailable() {
        let service = Service::new(ECHO, Duration::from_millis(50));
        let held = service.turn.clone().lock_owned().await;
        let answer = tokio::time::timeout(
            Duration::from_secs(5),
            relay(service.clone(), AdminRequest::Status),
        )
        .await
        .expect("still queued");
        assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
        drop(held);
        let answer = relay(service, AdminRequest::Status).await;
        assert_eq!(answer.status(), StatusCode::OK);
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn developer_mode_reads_without_a_password_and_has_no_jobs() {
        let server = Server::start(Mode::Developer, UNREACHED).await;
        for path in ["/", "/api/status"] {
            assert_eq!(server.get(path, "").await.0, 200, "{path}");
            // nginx has already checked whatever the browser sends.
            for _ in 0..6 {
                assert_eq!(server.get(path, &login("wrong")).await.0, 200, "{path}");
            }
        }
        assert_eq!(server.get("/api/report/nothing", "").await.0, 404);
        assert_eq!(server.get("/api/job", "").await.0, 404);
        assert_eq!(server.post(&page(), REPAIR).await.0, 404);
        assert_eq!(REACHED.load(Ordering::SeqCst), 0);
    }
}
