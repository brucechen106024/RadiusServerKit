//! Non-root Ubuntu management service behind the Nginx HTTPS ingress. It only reads; in general
//! mode it also passes the fixed operations to `rsk-admin`.
mod auth;
mod ops;
use axum::{
    extract::Path as AxumPath,
    http::{header, StatusCode},
    response::IntoResponse,
    Json,
};
use rsk_core::Mode;
use serde_json::{json, Value};
use std::{fs, path::Path, process::Command, time::Instant};
const REPORTS: &str = "/var/lib/radiusserverkit/reports";
const MODE: &str = "/etc/radiusserverkit/mode";
const HTPASSWD: &str = "/etc/radiusserverkit/web.htpasswd";
/// How the page is reached and what it cannot do, in this mode.
fn description(mode: Mode) -> (&'static str, [&'static str; 3]) {
    const MISSING: &str =
        "SQL users, physical NAS management, virtual wireless and packet decoder not implemented";
    match mode {
        Mode::Developer => (
            "loopback / authenticated HTTPS tunnel",
            [
                "Read-only management API in this alpha",
                "Privileged operations through Windows SSH controller",
                MISSING,
            ],
        ),
        Mode::General => (
            "LAN HTTPS / password sign-in",
            [
                "Web operations are limited to repair, test, lab setup and rollback",
                "Other privileged operations through Windows SSH controller",
                MISSING,
            ],
        ),
    }
}
/// The services shown on the page. `rsk-admin` only runs in general mode.
fn watched(mode: Mode) -> Vec<&'static str> {
    let mut services = vec!["rsk-radius", "rsk-web", "rsk-nginx", "mariadb"];
    if mode == Mode::General {
        services.push("rsk-admin");
    }
    services
}
async fn status(mode: Mode) -> Json<Value> {
    let values=tokio::task::spawn_blocking(move ||{
        let services:serde_json::Map<String,Value>=watched(mode).iter().map(|s|{
            let state=Command::new("systemctl").args(["is-active",s]).output().map(|x|String::from_utf8_lossy(&x.stdout).trim().to_owned()).unwrap_or_else(|_|"unknown".into());
            (s.to_string(),json!(state))
        }).collect();
        let (reached, limitations) = description(mode);
        let mut values = json!({"version":rsk_core::VERSION,"services":services,"capabilities":rsk_lab::capabilities(),"mode":reached,"limitations":limitations});
        // Only the general mode page starts the test, which needs these tools.
        if mode == Mode::General {
            values["lab_ready"] = json!(rsk_lab::ready());
        }
        values
    }).await.unwrap_or_else(|_|json!({"error":"status worker failed"}));
    Json(values)
}
fn valid_id(id: &str) -> bool {
    id.len() == 12 && id.bytes().all(|b| b.is_ascii_hexdigit())
}
fn report_path(dir: &Path, id: &str) -> Option<std::path::PathBuf> {
    if !valid_id(id) {
        return None;
    }
    let p = dir.join(format!("{id}.json"));
    if fs::symlink_metadata(&p).ok()?.file_type().is_file() {
        Some(p)
    } else {
        None
    }
}
async fn reports() -> impl IntoResponse {
    match collect(Path::new(REPORTS)) {
        Ok(docs) => Json(docs).into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "report directory missing or unreadable",
        )
            .into_response(),
    }
}
/// The reports in `dir`. A directory that is absent, linked or unreadable is not an empty list.
fn collect(dir: &Path) -> std::io::Result<Vec<Value>> {
    if !fs::symlink_metadata(dir)?.is_dir() {
        return Err(std::io::ErrorKind::NotADirectory.into());
    }
    let mut docs = Vec::<Value>::new();
    for p in fs::read_dir(dir)?.flatten().take(100) {
        let q = p.path();
        if let Some(id) = q.file_stem().and_then(|p| p.to_str()) {
            if q.extension().and_then(|x| x.to_str()) != Some("json") {
                continue;
            }
            if let Some(p) = report_path(dir, id) {
                if let Ok(bytes) = fs::read(p) {
                    if let Ok(doc) = serde_json::from_slice(&bytes) {
                        docs.push(doc)
                    }
                }
            }
        }
    }
    Ok(docs)
}
async fn report(AxumPath(id): AxumPath<String>) -> impl IntoResponse {
    if let Some(p) = report_path(Path::new(REPORTS), &id) {
        if let Ok(data) = fs::read(p) {
            return ([(header::CONTENT_TYPE, "application/json")], data).into_response();
        }
    }
    StatusCode::NOT_FOUND.into_response()
}
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mode = ops::server_mode(Path::new(MODE));
    let guard = auth::Guard::new(HTPASSWD.into(), Instant::now);
    let routes = ops::router(mode, guard, ops::ask);
    let socket = tokio::net::TcpListener::bind("127.0.0.1:8000").await?;
    axum::serve(socket, routes).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsk_core::testing::TempDir;

    #[test]
    fn the_management_service_is_shown_only_where_it_runs() {
        assert!(watched(Mode::General).contains(&"rsk-admin"));
        assert!(!watched(Mode::Developer).contains(&"rsk-admin"));
    }
    #[test]
    fn only_a_twelve_hex_digit_id_names_a_report() {
        assert!(valid_id("0123456789ab"));
        for bad in [
            "",
            "0123456789a",
            "0123456789abc",
            "0123456789ag",
            "../../etc/pwd",
        ] {
            assert!(!valid_id(bad), "{bad}");
        }
    }
    #[test]
    fn only_regular_report_files_are_listed() {
        let dir = TempDir::new().unwrap();
        let file = |name: &str, text: &str| fs::write(dir.path().join(name), text).unwrap();
        file("0123456789ab.json", r#"{"run_id":"0123456789ab"}"#);
        file("notes.json", "{}");
        file("cccccccccccc.txt", "{}");
        file("dddddddddddd.json", "not json");
        fs::create_dir(dir.path().join("eeeeeeeeeeee.json")).unwrap();
        assert_eq!(
            collect(dir.path()).unwrap(),
            [json!({"run_id":"0123456789ab"})]
        );
        assert!(report_path(dir.path(), "0123456789ab").is_some());
        assert!(report_path(dir.path(), "eeeeeeeeeeee").is_none());
    }
    #[cfg(unix)]
    #[test]
    fn a_symlink_is_not_a_report() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("secret"), "{}").unwrap();
        std::os::unix::fs::symlink(
            dir.path().join("secret"),
            dir.path().join("ffffffffffff.json"),
        )
        .unwrap();
        assert!(report_path(dir.path(), "ffffffffffff").is_none());
    }
    #[test]
    fn a_missing_or_linked_report_directory_is_not_an_empty_list() {
        let dir = TempDir::new().unwrap();
        assert!(collect(&dir.path().join("absent")).is_err());
        assert_eq!(collect(dir.path()).unwrap(), Vec::<Value>::new());
        #[cfg(unix)]
        {
            let link = dir.path().join("link");
            std::os::unix::fs::symlink(dir.path(), &link).unwrap();
            assert!(collect(&link).is_err());
        }
    }
}
