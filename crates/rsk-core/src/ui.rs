//! Shared embedded WebUI. Only the controller receives a session token and target profiles.
use crate::{Mode, Operation, Target, VERSION};
use serde_json::{json, Value};

const TEMPLATE: &str = include_str!("../../../webui/index.html");
const STYLE: &str = include_str!("../../../webui/styles.css");
// The order matters: common declares the page helpers, main starts the page.
const SCRIPT: &str = concat!(
    include_str!("../../../webui/js/common.js"),
    include_str!("../../../webui/js/policy.js"),
    include_str!("../../../webui/js/install.js"),
    include_str!("../../../webui/js/controller.js"),
    include_str!("../../../webui/js/server.js"),
    include_str!("../../../webui/js/main.js"),
);

fn render(config: Value) -> String {
    // JSON embedded in an inert script element must not contain HTML tag delimiters.
    let config = config.to_string().replace('<', "\\u003c");
    TEMPLATE
        .replace("__RSK_STYLE__", STYLE)
        .replace("__RSK_SCRIPT__", SCRIPT)
        .replace("__RSK_CONFIG__", &config)
}

fn controller_config(token: &str, deploy: Option<Target>, build: Option<Target>) -> Value {
    let operations: Vec<_> = Operation::ALL
        .iter()
        .copied()
        .map(|op| {
            json!({
                "action": op.action(),
                "role": if op.uses_build_profile() { "build" } else { "deploy" },
                "confirmation": op.needs_confirmation(),
                "privileged": op.privileged(),
            })
        })
        .collect();
    json!({
        "mode": "controller",
        "version": VERSION,
        "token": token,
        "profiles": {"deploy": deploy, "build": build},
        "operations": operations,
    })
}

pub fn controller(token: &str, deploy: Option<Target>, build: Option<Target>) -> String {
    render(controller_config(token, deploy, build))
}

/// The server's own page. `operations` is what it may start: nothing in developer mode.
pub fn server(mode: Mode) -> String {
    let operations: Vec<_> = Operation::ALL
        .iter()
        .filter(|op| mode == Mode::General && op.web_maintenance())
        .map(|op| json!({"action": op.action()}))
        .collect();
    render(json!({"mode": "server", "version": VERSION, "operations": operations}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Mode;

    #[test]
    fn operations_match_authoritative_policy() {
        let data = controller_config("test", None, None);
        let rows = data["operations"].as_array().unwrap();
        assert_eq!(rows.len(), Operation::ALL.len());
        let mut seen = std::collections::HashSet::new();
        for row in rows {
            let action = row["action"].as_str().unwrap();
            assert!(seen.insert(action));
            let op = Operation::parse(action).unwrap();
            assert_eq!(row["confirmation"], json!(op.needs_confirmation()));
            assert_eq!(row["privileged"], json!(op.privileged()));
            assert_eq!(
                row["role"],
                json!(if op.uses_build_profile() {
                    "build"
                } else {
                    "deploy"
                })
            );
        }
    }

    #[test]
    fn embedded_config_cannot_end_script_and_server_has_no_credentials() {
        let html = controller("</script><script>INJECTED</script>", None, None);
        assert!(!html.contains("</script><script>INJECTED"));
        assert!(html.contains("\\u003c/script>"));
        for mode in [Mode::General, Mode::Developer] {
            let data = server_page_config(mode);
            assert_eq!(data["mode"], "server");
            assert!(data.get("token").is_none());
            assert!(data.get("profiles").is_none());
        }
    }
    fn server_page_config(mode: Mode) -> Value {
        let html = server(mode);
        let config = html
            .split(r#"<script id="rsk-config" type="application/json">"#)
            .nth(1)
            .unwrap()
            .split("</script>")
            .next()
            .unwrap();
        serde_json::from_str(config).unwrap()
    }
    #[test]
    fn only_general_mode_offers_operations_on_the_server_page() {
        assert_eq!(
            server_page_config(Mode::General)["operations"],
            json!([
                {"action":"lab-setup"},
                {"action":"test"},
                {"action":"rollback"},
                {"action":"repair"},
            ])
        );
        assert_eq!(server_page_config(Mode::Developer)["operations"], json!([]));
    }
    #[test]
    fn each_profile_is_shown_under_its_own_role() {
        let deploy = crate::testing::target();
        let build = Target {
            host: "192.0.2.99".into(),
            ..deploy.clone()
        };
        let data = controller_config("t", Some(deploy.clone()), Some(build.clone()));
        assert_eq!(data["profiles"]["deploy"], json!(deploy));
        assert_eq!(data["profiles"]["build"], json!(build));
    }
}
