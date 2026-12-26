//! One-client private network namespace runner; no host physical NIC or route modifications.
mod direct;
mod lab;
mod system;
mod verdict;
mod wired;
mod wired_host;
use anyhow::{bail, Result};
use lab::Lab;
use rsk_core::{aggregate, capture, path_str, random_hex, Case, Report, Status};
use serde_json::json;
use std::{fs, path::Path, process::Command};
use system::tool_exists;
const DATA: &str = "/var/lib/radiusserverkit";
const TOOLS: &[&str] = &[
    "ip",
    "freeradius",
    "radclient",
    "openssl",
    "nft",
    "hostapd",
    "hostapd_cli",
    "wpa_supplicant",
    "wpa_cli",
    "ping",
    "tcpdump",
    "eapol_test",
    "tshark",
];
pub fn capabilities() -> serde_json::Value {
    let tools: serde_json::Map<String, serde_json::Value> = TOOLS
        .iter()
        .map(|n| (n.to_string(), json!(tool_exists(n))))
        .collect();
    json!({"tools":tools,"wireless_module":Path::new("/sys/module/mac80211_hwsim").exists(),"note":"Runtime requires actual Linux namespace capabilities; wireless runner is not implemented."})
}
fn missing_prerequisite(mode: &str, exists: impl Fn(&str) -> bool) -> bool {
    let required = if mode == "wired" {
        &TOOLS[..11]
    } else {
        &TOOLS[..4]
    };
    mode == "wireless" || required.iter().any(|tool| !exists(tool))
}
/// Whether this host can run the baseline suite: the wired mode needs everything it uses.
pub fn ready() -> bool {
    ready_with(tool_exists)
}
fn ready_with(exists: impl Fn(&str) -> bool) -> bool {
    !missing_prerequisite("wired", &exists) && exists("eapol_test")
}
pub fn run(mode: &str, keep: bool) -> Result<Report> {
    if !["direct", "wired", "wireless"].contains(&mode) {
        bail!("Invalid lab mode")
    }
    if missing_prerequisite(mode, tool_exists) {
        let report = Report {
            run_id: random_hex(6),
            mode: mode.into(),
            status: Status::Blocked,
            cases: vec![Case {
                name: "capability".into(),
                status: Status::Blocked,
                detail: "Missing required tools or wireless runner not implemented".into(),
            }],
        };
        save_report(&report)?;
        return Ok(report);
    }
    let mut lab = Lab::new()?;
    let result = lab.start(mode == "wired").and_then(|_| {
        if mode == "wired" {
            lab.wired()
        } else {
            lab.direct()
        }
    });
    if let Err(e) = result {
        lab.cases.push(Case {
            name: "runner".into(),
            status: Status::Fail,
            detail: format!(
                "{}; inspect retained root-only evidence",
                e.to_string().chars().take(300).collect::<String>()
            ),
        });
    }
    let left = lab.cleanup();
    if !left.is_empty() {
        lab.case(
            "cleanup",
            false,
            &format!("Remove by hand: {}", left.join(", ")),
        );
    }
    let report = Report {
        run_id: lab.id.clone(),
        mode: mode.into(),
        status: aggregate(&lab.cases),
        cases: lab.cases.clone(),
    };
    save_report(&report)?;
    if !keep && left.is_empty() {
        fs::remove_dir_all(&lab.dir)?;
    }
    Ok(report)
}
fn save_report(report: &Report) -> Result<()> {
    let dir = Path::new(DATA).join("reports");
    fs::create_dir_all(&dir)?;
    let file = dir.join(format!("{}.json", report.run_id));
    fs::write(&file, serde_json::to_vec_pretty(report)?)?;
    capture(Command::new("chown").args(["root:rskweb", path_str(&file)?]))?
        .ensure("report owner")?;
    capture(Command::new("chmod").args(["640", path_str(&file)?]))?.ensure("report mode")?;
    Ok(())
}

#[cfg(test)]
mod root_tests {
    use super::*;

    #[test]
    fn a_lab_is_blocked_without_its_tools() {
        let without = |name: &'static str| move |tool: &str| tool != name;
        assert!(!missing_prerequisite("direct", |_| true));
        assert!(!missing_prerequisite("wired", |_| true));
        assert!(
            missing_prerequisite("wireless", |_| true),
            "no wireless runner"
        );
        assert!(missing_prerequisite("direct", without("radclient")));
        assert!(!missing_prerequisite("direct", without("hostapd")));
        assert!(missing_prerequisite("wired", without("hostapd")));
    }
    #[test]
    fn a_host_is_ready_only_with_every_tool_the_baseline_suite_uses() {
        let without = |name: &'static str| move |tool: &str| tool != name;
        assert!(ready_with(|_| true));
        assert!(!ready_with(without("radclient")));
        assert!(!ready_with(without("hostapd")));
        assert!(
            !ready_with(without("eapol_test")),
            "the direct mode runs EAP with it"
        );
        // Only the wireless mode would need these, and it has no runner.
        assert!(ready_with(without("tshark")));
    }
    #[test]
    fn an_unknown_mode_is_refused() {
        assert!(run("bogus", false).is_err());
    }
}
