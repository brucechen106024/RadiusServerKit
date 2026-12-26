use crate::{
    provision::{self, Event, Login},
    Backend, BACKEND,
};
use anyhow::Result;
use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use rsk_core::{
    random_hex, verify_target_snapshot, Mode, Operation, SudoAuth, SudoPassword, Target,
};
use rsk_deploy::{InitialPassword, WebAccess};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
#[derive(Clone)]
struct App {
    token: String,
    host: String,
    project: PathBuf,
    job: Arc<Mutex<Value>>,
    backend: Backend,
}
#[derive(Deserialize)]
struct Request {
    action: String,
    confirm: bool,
    #[serde(default)]
    sudo_password: Option<String>,
    #[serde(default)]
    reviewed_target: Option<Target>,
}
#[derive(Deserialize)]
struct FingerprintRequest {
    host: String,
    port: u16,
    username: String,
}
#[derive(Deserialize)]
struct InstallRequest {
    host: String,
    port: u16,
    username: String,
    fingerprint: String,
    password: String,
    mode: String,
    confirm: bool,
}
fn same_host(h: &HeaderMap, app: &App) -> bool {
    h.get("host").and_then(|v| v.to_str().ok()) == Some(app.host.as_str())
}
fn authenticated(h: &HeaderMap, app: &App) -> bool {
    same_host(h, app)
        && h.get("x-rsk-token").and_then(|v| v.to_str().ok()) == Some(app.token.as_str())
}
fn err(code: StatusCode, msg: &str) -> Response {
    (code, Json(json!({"error":msg}))).into_response()
}
/// The WebUI goes by `code` (webui/js/policy.js); the wording is free to change.
fn target_changed() -> Response {
    let body = json!({"code":"target_changed","error":"Target changed; refresh and review it"});
    (StatusCode::CONFLICT, Json(body)).into_response()
}
async fn index(State(app): State<App>, headers: HeaderMap) -> Response {
    if !same_host(&headers, &app) {
        return err(StatusCode::FORBIDDEN, "Invalid host");
    }
    let html = rsk_core::ui::controller(
        &app.token,
        (app.backend.profile)(false).ok(),
        (app.backend.profile)(true).ok(),
    );
    (
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Html(html),
    )
        .into_response()
}
/// The body of a POST that came from this page, or the refusal to answer with.
fn posted<T>(
    headers: &HeaderMap,
    app: &App,
    body: Result<Json<T>, JsonRejection>,
) -> Result<T, Response> {
    if !authenticated(headers, app)
        || headers.get("origin").and_then(|v| v.to_str().ok())
            != Some(format!("http://{}", app.host).as_str())
    {
        return Err(err(StatusCode::FORBIDDEN, "Invalid origin or token"));
    }
    // The parser's own message can quote the body, which may hold the password.
    match body {
        Ok(Json(req)) => Ok(req),
        Err(e) if e.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            Err(err(StatusCode::PAYLOAD_TOO_LARGE, "Request too large"))
        }
        Err(_) => Err(err(StatusCode::BAD_REQUEST, "Invalid request")),
    }
}
/// Makes `started` the job, unless one is running: there is only ever one.
fn claim(app: &App, started: Value) -> Result<(), Response> {
    let mut job = app
        .job
        .lock()
        .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Job lock failure"))?;
    if job["state"] == "running" {
        return Err(err(StatusCode::CONFLICT, "Operation already running"));
    }
    *job = started;
    Ok(())
}
fn accepted() -> Response {
    (StatusCode::ACCEPTED, Json(json!({"state":"running"}))).into_response()
}
async fn status(State(app): State<App>, headers: HeaderMap) -> Response {
    if !authenticated(&headers, &app) {
        return err(StatusCode::FORBIDDEN, "Invalid token");
    }
    match app.job.lock() {
        Ok(mut job) => {
            let reply = job.clone();
            // The initial web password is given out once, then forgotten.
            if let Some(access) = job.get_mut("access").and_then(Value::as_object_mut) {
                access.remove("password");
            }
            Json(reply).into_response()
        }
        Err(_) => err(StatusCode::INTERNAL_SERVER_ERROR, "Job lock failure"),
    }
}
async fn start_job(
    State(app): State<App>,
    headers: HeaderMap,
    body: Result<Json<Request>, JsonRejection>,
) -> Response {
    let req = match posted(&headers, &app, body) {
        Ok(req) => req,
        Err(refusal) => return refusal,
    };
    let op = match Operation::parse(&req.action) {
        Ok(o) => o,
        Err(_) => return err(StatusCode::BAD_REQUEST, "Unknown action"),
    };
    if op.needs_confirmation() && !req.confirm {
        return err(StatusCode::BAD_REQUEST, "Confirmation required");
    }
    let auth = match SudoAuth::from_field(op, req.sudo_password.unwrap_or_default()) {
        Ok(a) => a,
        Err(_) => return err(StatusCode::BAD_REQUEST, "Invalid sudo password"),
    };
    let Some(reviewed) = req.reviewed_target.as_ref() else {
        return err(StatusCode::BAD_REQUEST, "Review the selected target first");
    };
    let target = match (app.backend.profile)(op.uses_build_profile()) {
        Ok(t) => match verify_target_snapshot(reviewed, t) {
            Ok(verified) => verified,
            Err(_) => return target_changed(),
        },
        Err(_) => return err(StatusCode::BAD_REQUEST, "Run connect in CMD first"),
    };
    if let Err(refusal) = claim(&app, json!({"state":"running","operation":op.action()})) {
        return refusal;
    }
    let job = app.job.clone();
    let project = app.project.clone();
    let execute = app.backend.execute;
    tokio::task::spawn_blocking(move || {
        // A panic must not leave the job `running`: every later request would be refused.
        // Its payload is arbitrary text, so it is not reported.
        let result = catch_unwind(AssertUnwindSafe(|| {
            execute(target, op, &project, req.confirm, auth, None)
        }))
        .unwrap_or_else(|_| Err(anyhow::anyhow!("Operation crashed; remote state unknown")));
        if let Ok(mut j) = job.lock() {
            *j = match result {
                Ok(v) => json!({"state":if v.exit_code==0{"done"}else{"failed"},"result":v}),
                Err(e) => json!({"state":"failed","error":e.to_string()}),
            };
        }
    });
    accepted()
}
async fn fingerprint(
    State(app): State<App>,
    headers: HeaderMap,
    body: Result<Json<FingerprintRequest>, JsonRejection>,
) -> Response {
    let req = match posted(&headers, &app, body) {
        Ok(req) => req,
        Err(refusal) => return refusal,
    };
    let read = app.backend.fingerprint;
    match tokio::task::spawn_blocking(move || read(&req.host, &req.username, req.port)).await {
        Ok(Ok(fingerprint)) => Json(json!({"fingerprint":fingerprint})).into_response(),
        Ok(Err(e)) => err(StatusCode::BAD_REQUEST, &format!("{e:#}")),
        Err(_) => err(StatusCode::INTERNAL_SERVER_ERROR, "Operation crashed"),
    }
}
async fn start_install(
    State(app): State<App>,
    headers: HeaderMap,
    body: Result<Json<InstallRequest>, JsonRejection>,
) -> Response {
    let req = match posted(&headers, &app, body) {
        Ok(req) => req,
        Err(refusal) => return refusal,
    };
    if !req.confirm {
        return err(StatusCode::BAD_REQUEST, "Confirmation required");
    }
    let mode = match req.mode.as_str() {
        // The server keeps the mode it has, or a new one chooses.
        "auto" => None,
        "general" => Some(Mode::General),
        "developer" => Some(Mode::Developer),
        _ => return err(StatusCode::BAD_REQUEST, "Invalid mode"),
    };
    let target = Target {
        host: req.host,
        username: req.username,
        port: req.port,
        fingerprint: req.fingerprint,
    };
    if let Err(e) = target.validate() {
        return err(StatusCode::BAD_REQUEST, &e.to_string());
    }
    let auth = match SudoPassword::new(req.password.into_bytes()) {
        Ok(password) => SudoAuth::Password(password),
        Err(_) => return err(StatusCode::BAD_REQUEST, "Invalid password"),
    };
    let steps: Vec<_> = provision::step_names()
        .map(|name| json!({"name":name,"status":"pending"}))
        .collect();
    let started = json!({"state":"running","operation":"install","steps":steps,"warnings":[]});
    if let Err(refusal) = claim(&app, started) {
        return refusal;
    }
    let (job, project, backend) = (app.job.clone(), app.project.clone(), app.backend);
    tokio::task::spawn_blocking(move || install(backend, &project, target, auth, mode, &job));
    accepted()
}
fn update(job: &Mutex<Value>, change: impl FnOnce(&mut Value)) {
    if let Ok(mut job) = job.lock() {
        change(&mut job);
    }
}
/// Gives the step that is running, if any, its final status.
fn end_step(job: &mut Value, status: &str) {
    for step in job["steps"].as_array_mut().into_iter().flatten() {
        if step["status"] == "running" {
            step["status"] = status.into();
        }
    }
}
/// The step before is done; the next one of this name, as "status" comes twice, is running.
fn start_step(job: &mut Value, name: &str) {
    end_step(job, "done");
    let mut steps = job["steps"].as_array_mut().into_iter().flatten();
    if let Some(step) = steps.find(|s| s["name"] == name && s["status"] == "pending") {
        step["status"] = "running".into();
    }
}
fn warn(job: &mut Value, warning: String) {
    if let Some(warnings) = job["warnings"].as_array_mut() {
        warnings.push(warning.into());
    }
}
fn access_value(access: WebAccess) -> Value {
    let mut value = json!({"general":access.general,"address":access.address,"first":access.first});
    if let InitialPassword::Text(password) = access.password {
        value["password"] = password.into();
    }
    value
}
/// Runs `provision` for the web page, keeping `job` up to date as it goes.
fn install(
    backend: Backend,
    project: &Path,
    target: Target,
    auth: SudoAuth,
    mode: Option<Mode>,
    job: &Mutex<Value>,
) {
    // Whatever a server or a tool says, the password it was given is not passed on.
    let secret = auth.for_step(Operation::Deploy);
    let clean = |text: &str| match &secret {
        SudoAuth::Password(password) => password.redact(text),
        _ => text.into(),
    };
    let mut report = |event: Event| match event {
        Event::Step(name) => update(job, |job| {
            start_step(job, name);
            // Enrollment saved the profile: the page reviews operations against it from now on.
            if name == Operation::Check.action() {
                job["target"] = json!(target);
            }
        }),
        Event::Warning(line) => update(job, |job| warn(job, clean(line))),
        Event::Failed { result, summary } => update(job, |job| {
            end_step(job, "failed");
            job["result"] = json!({"exit_code":result.exit_code,
                "stdout":clean(&result.stdout),"stderr":clean(&result.stderr)});
            job["error"] = clean(summary).into();
        }),
        // The server is asked before the job is locked: that takes a while.
        Event::Installed { first, auth } => match (backend.access)(target.clone(), auth, first) {
            Ok(access) => update(job, |job| job["access"] = access_value(access)),
            Err(_) => update(job, |job| {
                warn(job, format!(
                        "The deployment succeeded, but the server could not be asked for its web address.\n{}",
                        rsk_deploy::password_look_up()
                    ))
            }),
        },
        Event::Done => {}
    };
    // A panic must not leave the job `running`; its payload is arbitrary text and not reported.
    let result = catch_unwind(AssertUnwindSafe(|| {
        provision::run(
            backend,
            project,
            target.clone(),
            auth,
            mode,
            Login::Password,
            &mut report,
        )
    }))
    .unwrap_or_else(|_| Err(anyhow::anyhow!("Operation crashed; remote state unknown")));
    update(job, |job| {
        if let Err(e) = &result {
            let mut error = clean(&format!("{e:#}"));
            let stale = job["steps"][0]["status"] == "running";
            if stale {
                error.push_str("\nRun build_release.bat --all, then try again.");
            }
            job["error"] = error.into();
        }
        let done = matches!(result, Ok(0));
        end_step(job, if done { "done" } else { "failed" });
        job["state"] = if done { "done" } else { "failed" }.into();
    });
}
fn router(app: App) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/api/job", get(status).post(start_job))
        .route("/api/fingerprint", post(fingerprint))
        .route("/api/install", post(start_install))
        .layer(DefaultBodyLimit::max(4096))
        .with_state(app)
}
pub async fn start(project: PathBuf) -> Result<()> {
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let host = format!("127.0.0.1:{}", socket.local_addr()?.port());
    let app = App {
        token: random_hex(32),
        host: host.clone(),
        project,
        job: Arc::new(Mutex::new(json!({"state":"idle"}))),
        backend: BACKEND,
    };
    let routes = router(app);
    let url = format!("http://{host}/");
    println!("{url}");
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", &url])
            .spawn();
    }
    axum::serve(socket, routes).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsk_core::Mode;
    use rsk_deploy::{InitialPassword, WebAccess};
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

    /// The build profile differs from the deployment one, so a mix-up shows.
    const PROFILE: fn(bool) -> Result<Target> = |build| {
        let mut target = rsk_core::testing::target();
        if build {
            target.host = "192.0.2.99".into();
        }
        Ok(target)
    };

    /// Succeeds, fails, errors or panics by the action asked for.
    const BACKEND: Backend = Backend {
        profile: PROFILE,
        verify: |_| panic!("the web UI does not verify"),
        enroll: |_| panic!("the web UI does not enroll"),
        prompt: || panic!("the web UI has its own password field"),
        say: |_| panic!("only provision speaks through the backend"),
        // A web deployment leaves the server's mode as it is.
        execute: |_, op, _, _, _, mode| match op {
            _ if mode.is_some() => panic!("the web UI asked for a mode"),
            Operation::Report => anyhow::bail!("no route"),
            Operation::Check => panic!("SECRETMARK"),
            // Still running when the next request arrives.
            Operation::LabPreflight => {
                std::thread::sleep(std::time::Duration::from_secs(2));
                Ok(rsk_core::Outcome {
                    exit_code: 0,
                    stdout: String::new(),
                    stderr: String::new(),
                })
            }
            op => Ok(rsk_core::Outcome {
                exit_code: i32::from(op != Operation::Status),
                stdout: op.action().into(),
                stderr: String::new(),
            }),
        },
        // The page is not a terminal: it never asks about an installation or shows its password.
        first_install: |_| panic!("the web page does not look for a first installation"),
        welcome: |_, _, _, _| panic!("the web page shows no welcome"),
        show: |_| panic!("the web page shows nothing"),
        enroll_password: |_, _| panic!("the web UI does not enroll"),
        access: |_, _, _| panic!("the web UI does not ask how the page is reached"),
        fingerprint: |_, _, _| panic!("the web UI does not read fingerprints"),
    };

    /// A running server and the job state it reports.
    async fn serve(job: Value) -> String {
        serve_with(BACKEND, job).await
    }
    async fn serve_with(backend: Backend, job: Value) -> String {
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = format!("127.0.0.1:{}", socket.local_addr().unwrap().port());
        let app = App {
            token: "good".into(),
            host: host.clone(),
            project: ".".into(),
            job: Arc::new(Mutex::new(job)),
            backend,
        };
        tokio::spawn(async move { axum::serve(socket, router(app)).await });
        host
    }
    /// Sends `request` to a fresh server; `{host}` stands for its address.
    async fn send(request: String) -> (u16, String) {
        send_to(serve(json!({"state":"idle"})).await, request).await
    }
    async fn send_to(host: String, request: String) -> (u16, String) {
        tokio::task::spawn_blocking(move || rsk_core::testing::http(&host, &request))
            .await
            .unwrap()
    }
    async fn post_from(host: &str, origin: &str, token: &str, body: String) -> (u16, String) {
        send(format!(
            "POST /api/job HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nX-RSK-Token: {token}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ))
        .await
    }
    async fn post(token: &str, body: String) -> (u16, String) {
        post_from("{host}", "http://{host}", token, body).await
    }
    async fn get(path: &str, host: &str, token: &str) -> u16 {
        send(format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nX-RSK-Token: {token}\r\nConnection: close\r\n\r\n"
        ))
        .await
        .0
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn another_host_or_origin_is_rejected() {
        let body = r#"{"action":"status","confirm":false}"#;
        for (host, origin) in [
            ("attacker.example", "http://{host}"),
            ("{host}", "http://attacker.example"),
            ("attacker.example", "http://attacker.example"),
        ] {
            let status = post_from(host, origin, "good", body.into()).await.0;
            assert_eq!(status, 403, "{host} {origin}");
        }
        for path in ["/", "/api/job"] {
            assert_eq!(get(path, "attacker.example", "good").await, 403, "{path}");
        }
        assert_eq!(get("/api/job", "{host}", "good").await, 200);
        assert_eq!(get("/api/job", "{host}", "bad").await, 403);
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn each_operation_is_checked_against_the_profile_of_its_role() {
        for (action, other_role) in [("build-linux", false), ("status", true)] {
            let body = json!({"action":action,"confirm":true,
                "reviewed_target":PROFILE(other_role).unwrap()});
            let (status, response) = post("good", body.to_string()).await;
            assert_eq!(status, 409, "{action}: {response}");
        }
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn the_page_shows_each_profile_under_its_role() {
        let request = "GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n";
        let (status, page) = send(request.into()).await;
        assert_eq!(status, 200);
        let config = page
            .split(r#"<script id="rsk-config" type="application/json">"#)
            .nth(1)
            .unwrap()
            .split("</script>")
            .next()
            .unwrap();
        let config: Value = serde_json::from_str(config).unwrap();
        assert_eq!(config["profiles"]["deploy"], json!(PROFILE(false).unwrap()));
        assert_eq!(config["profiles"]["build"], json!(PROFILE(true).unwrap()));
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn a_target_other_than_the_reviewed_one_is_refused() {
        let mut reviewed = rsk_core::testing::target();
        reviewed.host = "192.0.2.200".into();
        let body = json!({"action":"status","confirm":false,"reviewed_target":reviewed});
        let (status, response) = post("good", body.to_string()).await;
        assert_eq!(status, 409, "{response}");
        assert!(response.contains("target_changed"));
    }
    const BODY: &str = r#"{"action":"repair","confirm":false,"sudo_password":"SECRETMARK"}"#;

    #[tokio::test(flavor = "multi_thread")]
    async fn wrong_token_is_rejected() {
        assert_eq!(post("bad", BODY.into()).await.0, 403);
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn password_request_still_needs_confirmation() {
        let (status, response) = post("good", BODY.into()).await;
        assert_eq!(status, 400);
        assert!(response.contains("Confirmation required") && !response.contains("SECRETMARK"));
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn missing_target_snapshot_is_rejected_before_connecting() {
        let (status, response) =
            post("good", r#"{"action":"status","confirm":false}"#.into()).await;
        assert_eq!(status, 400);
        assert!(response.contains("Review the selected target first"));
    }

    #[tokio::test]
    async fn stale_target_reply_carries_the_code_the_webui_checks() {
        let response = target_changed();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["code"], "target_changed");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn oversized_body_is_rejected() {
        let body = format!(
            r#"{{"action":"repair","confirm":false,"sudo_password":"{}"}}"#,
            "a".repeat(5000)
        );
        assert_eq!(post("good", body).await.0, 413);
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn bad_json_does_not_echo_the_body() {
        let body = r#"{"action":"repair","confirm":"SECRETMARK"}"#;
        let (status, response) = post("good", body.into()).await;
        assert_eq!(status, 400);
        assert!(!response.contains("SECRETMARK"), "{response}");
    }

    /// Posts `action` to one server and returns the job once it is no longer running.
    async fn finished(host: &str, action: &str) -> Value {
        let target = PROFILE(Operation::parse(action).unwrap().uses_build_profile()).unwrap();
        let body = json!({"action":action,"confirm":true,"reviewed_target":target}).to_string();
        let post = format!(
            "POST /api/job HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\nX-RSK-Token: good\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let (status, response) = send_to(host.into(), post).await;
        assert_eq!(status, 202, "{response}");
        let get = format!(
            "GET /api/job HTTP/1.1\r\nHost: {host}\r\nX-RSK-Token: good\r\nConnection: close\r\n\r\n"
        );
        for _ in 0..100 {
            let response = send_to(host.into(), get.clone()).await.1;
            let job: Value =
                serde_json::from_str(response.split("\r\n\r\n").nth(1).unwrap()).unwrap();
            if job["state"] != "running" {
                return job;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("{action} stayed running");
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn a_finished_job_reports_how_it_ended() {
        let host = serve(json!({"state":"idle"})).await;
        let done = finished(&host, "status").await;
        assert_eq!(done["state"], "done");
        assert_eq!(done["result"]["stdout"], "status");
        let failed = finished(&host, "test").await;
        assert_eq!(failed["state"], "failed");
        assert_eq!(failed["result"]["exit_code"], 1);
        let error = finished(&host, "report").await;
        assert_eq!(error, json!({"state":"failed","error":"no route"}));
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn a_crashed_job_fails_and_the_next_one_still_runs() {
        let host = serve(json!({"state":"idle"})).await;
        let crashed = finished(&host, "check").await;
        assert_eq!(
            crashed,
            json!({"state":"failed","error":"Operation crashed; remote state unknown"})
        );
        assert_eq!(finished(&host, "status").await["state"], "done");
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn a_started_job_refuses_the_next_one() {
        let host = serve(json!({"state":"idle"})).await;
        let mut answers = Vec::new();
        for action in ["lab-preflight", "status"] {
            let body =
                json!({"action":action,"confirm":true,"reviewed_target":PROFILE(false).unwrap()})
                    .to_string();
            let post = format!(
                "POST /api/job HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\nX-RSK-Token: good\r\n\
                 Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            answers.push(send_to(host.clone(), post).await.0);
        }
        assert_eq!(answers, [202, 409]);
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn only_one_job_runs_at_a_time() {
        let host = serve(json!({"state":"running","operation":"repair"})).await;
        let body =
            json!({"action":"status","confirm":false,"reviewed_target":PROFILE(false).unwrap()})
                .to_string();
        let post = format!(
            "POST /api/job HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\nX-RSK-Token: good\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let (status, response) = send_to(host, post).await;
        assert_eq!(status, 409, "{response}");
        assert!(response.contains("already running"));
    }

    const SSH_PASSWORD: &str = "SECRETMARK-ssh-password";
    const WEB_PASSWORD: &str = "first-web-password";
    const PIN: &str = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

    fn outcome(exit_code: i32, stdout: String) -> Result<rsk_core::Outcome> {
        Ok(rsk_core::Outcome {
            exit_code,
            stdout,
            stderr: String::new(),
        })
    }
    fn sent(auth: &SudoAuth) -> bool {
        matches!(auth, SudoAuth::Password(p) if *p.line() == format!("{SSH_PASSWORD}\n").into_bytes())
    }
    /// An installation that succeeds: a first one, in general mode.
    const INSTALLS: Backend = Backend {
        verify: |_| Ok(()),
        enroll_password: |_, auth| {
            assert!(sent(auth), "enrolled without the password");
            Ok(())
        },
        first_install: |_| Ok(true),
        execute: |_, op, _, _, _, mode| {
            assert!(mode.is_none() || op == Operation::Deploy);
            outcome(0, String::new())
        },
        access: |target, auth, first| {
            assert!(sent(auth), "asked without the password");
            Ok(WebAccess {
                general: true,
                address: format!("https://{}", target.host),
                first,
                password: InitialPassword::Text(WEB_PASSWORD.into()),
            })
        },
        fingerprint: |host, username, port| match host {
            "192.0.2.250" => anyhow::bail!("Could not read the SSH host key"),
            _ => Ok(format!("{PIN} {username} {port}")),
        },
        ..BACKEND
    };

    fn install_body() -> Value {
        json!({"host":"192.0.2.7","port":22,"username":"admin","fingerprint":PIN,
            "password":SSH_PASSWORD,"mode":"auto","confirm":true})
    }
    fn post_text(path: &str, host: &str, origin: &str, token: &str, body: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nX-RSK-Token: {token}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }
    /// Status and JSON of a POST from the page itself.
    async fn call(host: &str, path: &str, body: &Value) -> (u16, Value) {
        let origin = format!("http://{host}");
        let request = post_text(path, host, &origin, "good", &body.to_string());
        let (status, response) = send_to(host.into(), request).await;
        (status, json_of(&response))
    }
    fn json_of(response: &str) -> Value {
        serde_json::from_str(response.split("\r\n\r\n").nth(1).unwrap()).unwrap()
    }
    async fn job(host: &str) -> Value {
        let get = format!(
            "GET /api/job HTTP/1.1\r\nHost: {host}\r\nX-RSK-Token: good\r\nConnection: close\r\n\r\n"
        );
        json_of(&send_to(host.into(), get).await.1)
    }
    async fn until(host: &str, done: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..250 {
            let job = job(host).await;
            if done(&job) {
                return job;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("the job never got there");
    }
    /// Starts an installation and returns the job as first seen once it has ended.
    async fn installed(host: &str) -> Value {
        let (status, response) = call(host, "/api/install", &install_body()).await;
        assert_eq!((status, &response), (202, &json!({"state":"running"})));
        until(host, |job| job["state"] != "running").await
    }
    /// The statuses of the nine steps, one letter each.
    fn marks(job: &Value) -> String {
        let steps = job["steps"].as_array().unwrap();
        let names: Vec<_> = steps.iter().map(|s| s["name"].as_str().unwrap()).collect();
        assert_eq!(names, provision::step_names().collect::<Vec<_>>());
        steps
            .iter()
            .map(|s| &s["status"].as_str().unwrap()[..1])
            .collect()
    }
    async fn server(backend: Backend) -> String {
        serve_with(backend, json!({"state":"idle"})).await
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_new_routes_take_only_requests_from_this_page() {
        let host = server(INSTALLS).await;
        let own = format!("http://{host}");
        for path in ["/api/fingerprint", "/api/install"] {
            for (to, origin, token) in [
                (host.as_str(), own.as_str(), "bad"),
                ("attacker.example", own.as_str(), "good"),
                (host.as_str(), "http://attacker.example", "good"),
            ] {
                let request = post_text(path, to, origin, token, &install_body().to_string());
                let status = send_to(host.clone(), request).await.0;
                assert_eq!(status, 403, "{path} {to} {origin} {token}");
            }
        }
        assert_eq!(job(&host).await, json!({"state":"idle"}));
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn a_fingerprint_is_read_or_the_reason_given() {
        let host = server(INSTALLS).await;
        let asked = |address: &str| json!({"host":address,"port":2222,"username":"admin"});
        let answer = call(&host, "/api/fingerprint", &asked("192.0.2.7")).await;
        let expected = json!({"fingerprint":format!("{PIN} admin 2222")});
        assert_eq!(answer, (200, expected));
        let answer = call(&host, "/api/fingerprint", &asked("192.0.2.250")).await;
        let expected = json!({"error":"Could not read the SSH host key"});
        assert_eq!(answer, (400, expected));
        let answer = call(&host, "/api/fingerprint", &json!({"host":"192.0.2.7"})).await;
        assert_eq!(answer, (400, json!({"error":"Invalid request"})));
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn an_installation_that_cannot_be_right_is_not_started() {
        let host = server(INSTALLS).await;
        for (field, value, reason) in [
            ("confirm", json!(false), "Confirmation required"),
            ("mode", json!("both"), "Invalid mode"),
            ("password", json!(""), "Invalid password"),
            ("password", json!("a\nb"), "Invalid password"),
            ("host", json!("-oProxyCommand=x"), "Invalid host"),
            (
                "fingerprint",
                json!("SHA256:short"),
                "Invalid SHA256 fingerprint",
            ),
            ("port", json!("SECRETMARK"), "Invalid request"),
        ] {
            let mut body = install_body();
            body[field] = value;
            let (status, response) = call(&host, "/api/install", &body).await;
            assert_eq!(status, 400, "{field}: {response}");
            let error = response["error"].as_str().unwrap();
            assert!(error.contains(reason), "{field}: {error}");
            assert!(!response.to_string().contains("SECRETMARK"), "{response}");
        }
        assert_eq!(job(&host).await, json!({"state":"idle"}));
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn a_running_installation_shows_its_progress_and_refuses_another() {
        static GO: AtomicBool = AtomicBool::new(false);
        let backend = Backend {
            execute: |_, op, _, _, _, _| {
                while op == Operation::LabSetup && !GO.load(SeqCst) {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                outcome(0, String::new())
            },
            ..INSTALLS
        };
        let host = server(backend).await;
        assert_eq!(call(&host, "/api/install", &install_body()).await.0, 202);
        // What a reloaded page or a second tab sees.
        let running = until(&host, |job| job["steps"][5]["status"] == "running").await;
        assert_eq!(running["state"], "running");
        assert_eq!(running["operation"], "install");
        assert_eq!(marks(&running), "dddddrppp");
        assert_eq!(running["warnings"], json!([]));
        let target = json!({"host":"192.0.2.7","port":22,"username":"admin","fingerprint":PIN});
        assert_eq!(running["target"], target);
        assert!(running.get("access").is_none() && running.get("error").is_none());

        let busy = json!({"error":"Operation already running"});
        let again = call(&host, "/api/install", &install_body()).await;
        assert_eq!(again, (409, busy.clone()));
        let operation =
            json!({"action":"status","confirm":false,"reviewed_target":PROFILE(false).unwrap()});
        assert_eq!(call(&host, "/api/job", &operation).await, (409, busy));
        GO.store(true, SeqCst);
        let done = until(&host, |job| job["state"] != "running").await;
        assert_eq!(done["state"], "done");
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn an_operation_in_progress_refuses_an_installation() {
        let host = serve_with(INSTALLS, json!({"state":"running","operation":"repair"})).await;
        assert_eq!(call(&host, "/api/install", &install_body()).await.0, 409);
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn the_initial_password_is_given_out_once() {
        let host = server(INSTALLS).await;
        let first = installed(&host).await;
        assert_eq!(first["state"], "done", "{first}");
        assert_eq!(marks(&first), "ddddddddd");
        let mut access = json!({"general":true,"address":"https://192.0.2.7","first":true,
            "password":WEB_PASSWORD});
        assert_eq!(first["access"], access);
        access.as_object_mut().unwrap().remove("password");
        let second = job(&host).await;
        assert_eq!(second["access"], access);
        assert!(!second.to_string().contains(WEB_PASSWORD));
        assert!(!first.to_string().contains(SSH_PASSWORD));
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn each_mode_reaches_the_deployment() {
        let backend = Backend {
            execute: |_, op, _, _, _, mode| {
                let mode = mode.map_or("auto", Mode::as_str);
                match op {
                    Operation::Deploy => anyhow::bail!("mode {mode}"),
                    _ => outcome(0, String::new()),
                }
            },
            ..INSTALLS
        };
        let host = server(backend).await;
        for mode in ["auto", "general", "developer"] {
            let mut body = install_body();
            body["mode"] = json!(mode);
            assert_eq!(call(&host, "/api/install", &body).await.0, 202);
            let failed = until(&host, |job| job["state"] != "running").await;
            let error = failed["error"].as_str().unwrap();
            assert!(error.ends_with(&format!("mode {mode}")), "{error}");
            assert_eq!(marks(&failed), "dddfppppp");
        }
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn a_step_that_exits_nonzero_is_marked_and_shown_without_the_password() {
        let backend = Backend {
            execute: |_, op, _, _, _, _| match op {
                Operation::LabSetup => outcome(
                    3,
                    format!("WARNING: echo {SSH_PASSWORD}\nbroke {SSH_PASSWORD}"),
                ),
                _ => outcome(0, String::new()),
            },
            ..INSTALLS
        };
        let host = server(backend).await;
        let failed = installed(&host).await;
        assert_eq!(failed["state"], "failed");
        assert_eq!(marks(&failed), "dddddfppp");
        assert_eq!(failed["warnings"], json!(["WARNING: echo [redacted]"]));
        assert_eq!(failed["result"]["exit_code"], 3);
        assert_eq!(
            failed["result"]["stdout"],
            "WARNING: echo [redacted]\nbroke [redacted]"
        );
        let error = failed["error"].as_str().unwrap();
        assert!(error.starts_with("Stopped at lab-setup."), "{error}");
        // Deployed all the same, so this is the only time the password can be told.
        assert_eq!(failed["access"]["password"], WEB_PASSWORD);
        assert!(!failed.to_string().contains(SSH_PASSWORD), "{failed}");
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn a_step_that_errors_is_marked_failed() {
        let backend = Backend {
            enroll_password: |_, _| anyhow::bail!("refused {SSH_PASSWORD}"),
            ..INSTALLS
        };
        let host = server(backend).await;
        let failed = installed(&host).await;
        assert_eq!(failed["state"], "failed");
        assert_eq!(marks(&failed), "dfppppppp");
        let error = failed["error"].as_str().unwrap();
        assert!(error.starts_with("Stopped at enroll."), "{error}");
        assert!(error.ends_with("refused [redacted]"), "{error}");
        // Nothing was saved or installed.
        for key in ["target", "access", "result"] {
            assert!(failed.get(key).is_none(), "{key}: {failed}");
        }
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn a_stale_build_says_what_to_run() {
        let backend = Backend {
            verify: |_| anyhow::bail!("Source tree changed since Linux build; rebuild first"),
            ..INSTALLS
        };
        let host = server(backend).await;
        let failed = installed(&host).await;
        assert_eq!(marks(&failed), "fpppppppp");
        let error = failed["error"].as_str().unwrap();
        assert!(error.contains("Source tree changed"), "{error}");
        assert!(error.contains("build_release.bat --all"), "{error}");
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn a_server_that_cannot_be_asked_leaves_the_installation_successful() {
        let backend = Backend {
            access: |_, _, _| anyhow::bail!("unreachable"),
            ..INSTALLS
        };
        let host = server(backend).await;
        let done = installed(&host).await;
        assert_eq!(done["state"], "done");
        assert!(done.get("access").is_none(), "{done}");
        let warning = done["warnings"][0].as_str().unwrap();
        assert!(warning.contains("web address"), "{warning}");
        assert!(warning.contains("admin-initial-password"), "{warning}");
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn a_crashed_installation_fails_and_can_be_started_again() {
        static CRASHED: AtomicBool = AtomicBool::new(false);
        let backend = Backend {
            execute: |_, op, _, _, _, _| {
                if op == Operation::Check && !CRASHED.swap(true, SeqCst) {
                    panic!("SECRETMARK");
                }
                outcome(0, String::new())
            },
            ..INSTALLS
        };
        let host = server(backend).await;
        let crashed = installed(&host).await;
        assert_eq!(crashed["state"], "failed");
        assert_eq!(crashed["error"], "Operation crashed; remote state unknown");
        assert_eq!(marks(&crashed), "ddfpppppp");
        assert_eq!(installed(&host).await["state"], "done");
    }
}
