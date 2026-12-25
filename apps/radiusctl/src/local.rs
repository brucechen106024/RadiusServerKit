use anyhow::Result;
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::get,
    Json, Router,
};
use rsk_core::{load_profile, load_target, random_hex, Operation};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
const HTML: &str = include_str!("../../../webui/local.html");
#[derive(Clone)]
struct App {
    token: String,
    host: String,
    project: PathBuf,
    job: Arc<Mutex<Value>>,
}
#[derive(Deserialize)]
struct Request {
    action: String,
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
async fn index(State(app): State<App>, headers: HeaderMap) -> Response {
    if !same_host(&headers, &app) {
        return err(StatusCode::FORBIDDEN, "Invalid host");
    }
    let target = load_target().ok();
    let info = serde_json::to_string(&target)
        .unwrap_or_else(|_| "null".into())
        .replace('<', "\\u003c");
    Html(
        HTML.replace("__TOKEN__", &app.token)
            .replace("__TARGET__", &info),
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
    Json(req): Json<Request>,
) -> Response {
    if !authenticated(&headers, &app)
        || headers.get("origin").and_then(|v| v.to_str().ok())
            != Some(format!("http://{}", app.host).as_str())
    {
        return err(StatusCode::FORBIDDEN, "Invalid origin or token");
    }
    let op = match Operation::parse(&req.action) {
        Ok(o) => o,
        Err(_) => return err(StatusCode::BAD_REQUEST, "Unknown action"),
    };
    if op.needs_confirmation() && !req.confirm {
        return err(StatusCode::BAD_REQUEST, "Confirmation required");
    }
    let target = match load_profile(op == Operation::BuildLinux) {
        Ok(t) => t,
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
    tokio::task::spawn_blocking(move || {
        let result = rsk_deploy::run_operation(
            target,
            op,
            &project,
            req.confirm,
            rsk_core::SudoAuth::NonInteractive,
        );
        if let Ok(mut j) = job.lock() {
            *j = match result {
                Ok(v) => json!({"state":if v.exit_code==0{"done"}else{"failed"},"result":v}),
                Err(e) => json!({"state":"failed","error":e.to_string()}),
            };
        }
    });
    (StatusCode::ACCEPTED, Json(json!({"state":"running"}))).into_response()
}
pub async fn start(project: PathBuf) -> Result<()> {
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let host = format!("127.0.0.1:{}", socket.local_addr()?.port());
    let app = App {
        token: random_hex(32),
        host: host.clone(),
        project,
        job: Arc::new(Mutex::new(json!({"state":"idle"}))),
    };
    let routes = Router::new()
        .route("/", get(index))
        .route("/api/job", get(status).post(start_job))
        .with_state(app);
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
