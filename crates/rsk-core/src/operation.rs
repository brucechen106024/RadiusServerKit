//! The fixed operation list and its policy: the only place that knows what each operation needs.
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// Declares the enum, `ALL` and the action names together, so none of them can miss an operation.
/// The order here is the order the WebUI shows.
macro_rules! operations {
    ($($variant:ident => $action:literal,)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Operation {
            $($variant,)+
        }
        impl Operation {
            pub const ALL: [Self; [$($action),+].len()] = [$(Self::$variant,)+];

            pub fn action(self) -> &'static str {
                match self {
                    $(Self::$variant => $action,)+
                }
            }
        }
    };
}

operations! {
    Check => "check",
    Status => "status",
    BuildLinux => "build-linux",
    Deploy => "deploy",
    Update => "update",
    LabPreflight => "lab-preflight",
    LabSetup => "lab-setup",
    LabDirect => "lab-direct",
    LabWired => "lab-wired",
    LabWiredKeep => "lab-wired-keep",
    LabWireless => "lab-wireless",
    Test => "test",
    Report => "report",
    Rollback => "rollback",
    Repair => "repair",
    LabClean => "lab-clean",
    Reset => "reset",
    Uninstall => "uninstall",
}

impl Operation {
    pub fn parse(s: &str) -> Result<Self> {
        let s = s.replace('-', "_");
        serde_json::from_value(serde_json::Value::String(s)).context("Unknown fixed operation")
    }
    /// Runs on the enrolled build host instead of the deployment target.
    pub fn uses_build_profile(self) -> bool {
        self == Self::BuildLinux
    }
    pub fn needs_confirmation(self) -> bool {
        !matches!(
            self,
            Self::Check | Self::Status | Self::Report | Self::LabPreflight
        )
    }
    /// Offered on the server's own web page in general mode.
    pub fn web_maintenance(self) -> bool {
        matches!(
            self,
            Self::LabSetup | Self::Test | Self::Rollback | Self::Repair
        )
    }
    /// The web operation with exactly this name; nothing is normalised for a web caller.
    pub fn parse_web(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|op| op.web_maintenance() && op.action() == name)
    }
    pub fn privileged(self) -> bool {
        !matches!(self, Self::Check | Self::Status | Self::BuildLinux)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_names_round_trip() {
        let all: [Operation; 18] = Operation::ALL;
        for op in all {
            assert_eq!(Operation::parse(op.action()).unwrap(), op);
        }
        assert!(Operation::parse("rm -rf /").is_err());
    }
    #[test]
    fn policy_of_every_operation() {
        let pick = |f: fn(Operation) -> bool| -> Vec<&str> {
            Operation::ALL
                .iter()
                .filter(|&&op| f(op))
                .map(|op| op.action())
                .collect()
        };
        assert_eq!(
            pick(|op| !op.needs_confirmation()),
            ["check", "status", "lab-preflight", "report"]
        );
        assert_eq!(
            pick(|op| !op.privileged()),
            ["check", "status", "build-linux"]
        );
        assert_eq!(pick(Operation::uses_build_profile), ["build-linux"]);
    }
    #[test]
    fn only_maintenance_operations_are_offered_on_the_web() {
        let web: Vec<&str> = Operation::ALL
            .iter()
            .filter(|op| op.web_maintenance())
            .map(|op| op.action())
            .collect();
        assert_eq!(web, ["lab-setup", "test", "rollback", "repair"]);
    }
    #[test]
    fn only_the_exact_name_of_a_web_operation_is_accepted_from_the_web() {
        assert_eq!(Operation::parse_web("lab-setup"), Some(Operation::LabSetup));
        assert_eq!(Operation::parse_web("repair"), Some(Operation::Repair));
        for name in ["uninstall", "deploy", "lab_setup", "repair; id", ""] {
            assert_eq!(Operation::parse_web(name), None, "{name}");
        }
    }
    #[test]
    fn lab_setup_installs_only_after_confirmation() {
        let op = Operation::parse("lab-setup").expect("lab-setup is a fixed operation");
        assert_eq!(op.action(), "lab-setup");
        assert!(op.needs_confirmation() && op.privileged());
    }
}
