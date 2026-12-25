//! Test report contract shared by the helper, the controller and the server UI.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "UPPERCASE")]
pub enum Status {
    Pass,
    Fail,
    Blocked,
    Skipped,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Case {
    pub name: String,
    pub status: Status,
    pub detail: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub run_id: String,
    pub mode: String,
    pub status: Status,
    pub cases: Vec<Case>,
}
pub fn aggregate(cases: &[Case]) -> Status {
    if cases.iter().any(|c| c.status == Status::Fail) {
        Status::Fail
    } else if cases.is_empty()
        || cases
            .iter()
            .any(|c| matches!(&c.status, Status::Blocked | Status::Skipped))
    {
        Status::Blocked
    } else {
        Status::Pass
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocked_is_not_pass() {
        assert_eq!(aggregate(&[]), Status::Blocked);
    }
    #[test]
    fn one_case_that_did_not_pass_decides_the_report() {
        let case = |status| Case {
            name: "c".into(),
            status,
            detail: String::new(),
        };
        assert_eq!(aggregate(&[case(Status::Pass)]), Status::Pass);
        for (other, expected) in [
            (Status::Fail, Status::Fail),
            (Status::Blocked, Status::Blocked),
            (Status::Skipped, Status::Blocked),
        ] {
            assert_eq!(aggregate(&[case(Status::Pass), case(other)]), expected);
        }
    }
}
