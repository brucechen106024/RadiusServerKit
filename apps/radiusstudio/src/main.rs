//! Native desktop controller. No duplicate deployment logic; uses rsk-deploy.
use rsk_core::{load_profile, load_target, Operation, SudoAuth};
use slint::ComponentHandle;
slint::slint! {
    import { VerticalBox, HorizontalBox, Button, ComboBox, CheckBox, TextEdit, LineEdit } from "std-widgets.slint";
    export component Studio inherits Window {
        title: "RadiusServerKit Studio";
        width: 880px;
        height: 600px;
        in-out property <string> target: "Not enrolled";
        in-out property <string> output: "No operation has run.";
        in-out property <bool> busy: false;
        callback execute(string, bool, string);
        VerticalBox {
            padding: 22px;
            spacing: 12px;
            Text { text: "RadiusServerKit Studio"; font-size: 24px; font-weight: 700; }
            Text { text: "Windows deployment and virtual 802.1X lab"; }
            Text { text: root.target; font-size: 16px; }
            Text { text: "First enrollment: radiusctl connect in CMD. The sudo password is used once and not stored; leave it empty to use sudo -n."; wrap: word-wrap; }
            HorizontalBox {
                operations := ComboBox { model: ["check", "status", "build-linux", "deploy", "update", "lab-preflight", "lab-setup", "lab-direct", "lab-wired", "lab-wired-keep", "lab-wireless", "test", "report", "repair", "rollback", "lab-clean", "uninstall", "reset"]; current-index: 0; }
                Button { text: root.busy ? "Running..." : "Run"; enabled: !root.busy; clicked => { root.execute(operations.current-value, consent.checked, sudo.text); sudo.text = ""; } }
            }
            HorizontalBox {
                Text { text: "sudo password"; vertical-alignment: center; }
                sudo := LineEdit { input-type: password; }
            }
            consent := CheckBox { text: "I authorize the selected operation"; }
            TextEdit { text: root.output; read-only: true; vertical-stretch: 1; }
        }
    }
}
fn main() -> anyhow::Result<()> {
    let ui = Studio::new().map_err(|e| anyhow::anyhow!("{e}"))?;
    if let Ok(t) = load_target() {
        ui.set_target(format!("{}@{}:{} · {}", t.username, t.host, t.port, t.fingerprint).into());
    }
    let weak = ui.as_weak();
    ui.on_execute(move |action, confirm, password| {
        let Some(window) = weak.upgrade() else { return };
        if window.get_busy() {
            return;
        }
        window.set_busy(true);
        window.set_output("Working…".into());
        let weak = weak.clone();
        let command = action.to_string();
        let password = password.to_string();
        std::thread::spawn(move || {
            let result = (|| {
                let op = Operation::parse(&command)?;
                let target = load_profile(op == Operation::BuildLinux)?;
                let project = std::env::current_dir()?;
                let auth = SudoAuth::from_field(op, password)?;
                let output = rsk_deploy::run_operation(target, op, &project, confirm, auth)?;
                Ok::<String, anyhow::Error>(serde_json::to_string_pretty(&output)?)
            })()
            .unwrap_or_else(|e| format!("ERROR: {e:#}"));
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_output(result.into());
                    ui.set_busy(false);
                }
            });
        });
    });
    ui.run().map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(())
}
