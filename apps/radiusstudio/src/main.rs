//! Native desktop controller. No duplicate deployment logic; uses rsk-deploy.
use rsk_core::{load_profile, verify_target_snapshot, Operation, SudoAuth, Target};
use slint::ComponentHandle;
use std::{cell::RefCell, rc::Rc};
slint::slint! {
    import { VerticalBox, HorizontalBox, Button, ComboBox, CheckBox, TextEdit, LineEdit } from "std-widgets.slint";
    export component Studio inherits Window {
        title: "RadiusServerKit Studio";
        width: 880px;
        height: 600px;
        in-out property <string> target: "Not enrolled";
        in-out property <string> output: "No operation has run.";
        in-out property <bool> busy: false;
        in-out property <string> reviewed-action: "";
        callback review(string);
        callback execute(string, bool, string);
        VerticalBox {
            padding: 22px;
            spacing: 12px;
            Text { text: "RadiusServerKit Studio"; font-size: 24px; font-weight: 700; }
            Text { text: "Windows deployment and virtual 802.1X lab"; }
            Text { text: root.target; font-size: 16px; wrap: word-wrap; }
            Text { text: "First enrollment: radiusctl connect in CMD. The sudo password is used once and not stored; leave it empty to use sudo -n."; wrap: word-wrap; }
            HorizontalBox {
                operations := ComboBox { model: ["check", "status", "build-linux", "deploy", "update", "lab-preflight", "lab-setup", "lab-direct", "lab-wired", "lab-wired-keep", "lab-wireless", "test", "report", "repair", "rollback", "lab-clean", "uninstall", "reset"]; current-index: 0; enabled: !root.busy;
                    selected(value) => { root.reviewed-action = ""; root.target = "Review selected target"; consent.checked = false; sudo.text = ""; }
                }
                Button { text: "Review target"; enabled: !root.busy; clicked => { consent.checked = false; sudo.text = ""; root.review(operations.current-value); } }
                Button { text: root.busy ? "Running..." : "Run"; enabled: !root.busy && root.reviewed-action == operations.current-value; clicked => { root.execute(operations.current-value, consent.checked, sudo.text); consent.checked = false; sudo.text = ""; root.reviewed-action = ""; } }
            }
            HorizontalBox {
                Text { text: "sudo password"; vertical-alignment: center; }
                sudo := LineEdit { input-type: password; }
            }
            consent := CheckBox { text: "I authorize the selected operation"; }
            Button { text: "Copy output"; clicked => { log.select-all(); log.copy(); } }
            log := TextEdit { text: root.output; read-only: true; vertical-stretch: 1; }
        }
    }
}
fn main() -> anyhow::Result<()> {
    let ui = Studio::new().map_err(|e| anyhow::anyhow!("{e}"))?;
    let reviewed = Rc::new(RefCell::new(None::<(Operation, Target)>));
    let review_state = reviewed.clone();
    let weak = ui.as_weak();
    ui.on_review(move |action| {
        let Some(window) = weak.upgrade() else { return };
        window.set_reviewed_action("".into());
        *review_state.borrow_mut() = None;
        let result = Operation::parse(&action.to_string()).and_then(|op| {
            let target = load_profile(op == Operation::BuildLinux)?;
            Ok((op, target))
        });
        match result {
            Ok((op, target)) => {
                let role = if op == Operation::BuildLinux {
                    "Build"
                } else {
                    "Deploy"
                };
                window.set_target(
                    format!(
                        "{role}: {}@{}:{} · {}",
                        target.username, target.host, target.port, target.fingerprint
                    )
                    .into(),
                );
                window.set_reviewed_action(action);
                *review_state.borrow_mut() = Some((op, target));
            }
            Err(e) => window.set_target(format!("Review failed: {e:#}").into()),
        }
    });
    let weak = ui.as_weak();
    ui.on_execute(move |action, confirm, password| {
        let Some(window) = weak.upgrade() else { return };
        if window.get_busy() {
            return;
        }
        let Ok(op) = Operation::parse(&action.to_string()) else {
            window.set_output("ERROR: unknown operation".into());
            return;
        };
        let Some((reviewed_op, snapshot)) = reviewed.borrow_mut().take() else {
            window.set_output("ERROR: review the selected target first".into());
            return;
        };
        if reviewed_op != op {
            window.set_output("ERROR: operation changed; review the selected target".into());
            return;
        }
        window.set_busy(true);
        window.set_output("Working…".into());
        let weak = weak.clone();
        let password = password.to_string();
        std::thread::spawn(move || {
            let result = (|| {
                let target =
                    verify_target_snapshot(&snapshot, load_profile(op == Operation::BuildLinux)?)?;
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
