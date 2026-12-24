//! Non-root, read-only Ubuntu management service; Nginx is the authenticated HTTPS ingress.
use axum::{
    extract::Path as AxumPath,
    http::{header, StatusCode},
    response::{Html, IntoResponse},
    routing::get,
    Json, Router,
};
use serde_json::{json, Value};
use std::{fs, path::Path, process::Command};
const HTML: &str = include_str!("../../../webui/server.html");
const REPORTS: &str = "/var/lib/radiusserverkit/reports";
async fn index() -> Html<&'static str> {
    Html(HTML)
}
async fn status() -> Json<Value> {
    let values=tokio::task::spawn_blocking(||{
        let services:serde_json::Map<String,Value>=["rsk-radius","rsk-web","rsk-nginx","mariadb"].iter().map(|s|{
            let state=Command::new("systemctl").args(["is-active",s]).output().map(|x|String::from_utf8_lossy(&x.stdout).trim().to_owned()).unwrap_or_else(|_|"unknown".into());
            (s.to_string(),json!(state))
        }).collect();
        json!({"version":rsk_core::VERSION,"services":services,"capabilities":rsk_lab::capabilities(),"mode":"loopback / authenticated HTTPS tunnel","limitations":["Read-only management API in this alpha","Privileged operations through Windows SSH controller","SQL users, physical NAS management, virtual wireless and packet decoder not implemented"]})
    }).await.unwrap_or_else(|_|json!({"error":"status worker failed"}));
    Json(values)
}
fn valid_id(id: &str) -> bool {
    id.len() == 12 && id.bytes().all(|b| b.is_ascii_hexdigit())
}
fn report_path(id: &str) -> Option<std::path::PathBuf> {
    if !valid_id(id) {
        return None;
    }
    let p = Path::new(REPORTS).join(format!("{id}.json"));
    if fs::symlink_metadata(&p).ok()?.file_type().is_file() {
        Some(p)
    } else {
        None
    }
}
async fn reports() -> Json<Value> {
    let mut docs = Vec::<Value>::new();
    if let Ok(files) = fs::read_dir(REPORTS) {
        for p in files.flatten().take(100) {
            let q = p.path();
            if let Some(id) = q.file_stem().and_then(|p| p.to_str()) {
                if q.extension().and_then(|x| x.to_str()) != Some("json") {
                    continue;
                }
                if let Some(p) = report_path(id) {
                    if let Ok(bytes) = fs::read(p) {
                        if let Ok(doc) = serde_json::from_slice(&bytes) {
                            docs.push(doc)
                        }
                    }
                }
            }
        }
    }
    Json(json!(docs))
}
async fn report(AxumPath(id): AxumPath<String>) -> impl IntoResponse {
    if let Some(p) = report_path(&id) {
        if let Ok(data) = fs::read(p) {
            return ([(header::CONTENT_TYPE, "application/json")], data).into_response();
        }
    }
    StatusCode::NOT_FOUND.into_response()
}
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let routes = Router::new()
        .route("/", get(index))
        .route("/api/status", get(status))
        .route("/api/reports", get(reports))
        .route("/api/report/{id}", get(report));
    let socket = tokio::net::TcpListener::bind("127.0.0.1:8000").await?;
    axum::serve(socket, routes).await?;
    Ok(())
}
