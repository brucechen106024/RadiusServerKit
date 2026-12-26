use crate::{Backend, BACKEND};
use anyhow::Result;
use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::get,
    Json, Router,
};
use rsk_core::{random_hex, verify_target_snapshot, Operation, SudoAuth, Target};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    path::PathBuf,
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
async fn status(State(app): State<App>, headers: HeaderMap) -> Response {
    if !authenticated(&headers, &app) {
        return err(StatusCode::FORBIDDEN, "Invalid token");
    }
    match app.job.lock() {
        Ok(j) => Json(j.clone()).into_response(),
        Err(_) => err(StatusCode::INTERNAL_SERVER_ERROR, "Job lock failure"),
    }
}
async fn start_job(
    State(app): State<App>,
    headers: HeaderMap,
    body: Result<Json<Request>, JsonRejection>,
) -> Response {
    if !authenticated(&headers, &app)
        || headers.get("origin").and_then(|v| v.to_str().ok())
            != Some(format!("http://{}", app.host).as_str())
    {
        return err(StatusCode::FORBIDDEN, "Invalid origin or token");
    }
    // The parser's own message can quote the body, which may hold the password.
    let req = match body {
        Ok(Json(req)) => req,
        Err(e) if e.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            return err(StatusCode::PAYLOAD_TOO_LARGE, "Request too large")
        }
        Err(_) => return err(StatusCode::BAD_REQUEST, "Invalid request"),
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
    {
        let mut j = match app.job.lock() {
            Ok(v) => v,
            Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Job lock failure"),
        };
        if j["state"] == "running" {
            return err(StatusCode::CONFLICT, "Operation already running");
        }
        *j = json!({"state":"running","operation":op.action()});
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
    (StatusCode::ACCEPTED, Json(json!({"state":"running"}))).into_response()
}
fn router(app: App) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/api/job", get(status).post(start_job))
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
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = format!("127.0.0.1:{}", socket.local_addr().unwrap().port());
        let app = App {
            token: "good".into(),
            host: host.clone(),
            project: ".".into(),
            job: Arc::new(Mutex::new(job)),
            backend: BACKEND,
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
}
