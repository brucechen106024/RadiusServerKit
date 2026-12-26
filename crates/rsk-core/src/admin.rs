//! Messages between the web service and the local management service.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AdminRequest {
    /// `action` is a fixed operation name; `from` is the caller's address, for the audit record.
    Start {
        action: String,
        from: String,
    },
    Status,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    Idle,
    Running,
    /// Past the time limit and still running: it is not stopped.
    Overdue,
    Done,
    Failed,
}

/// The current or last operation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    pub state: JobState,
    pub action: Option<String>,
    pub exit_code: Option<i32>,
    pub output: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_and_jobs_round_trip_as_lowercase_json() {
        let start = AdminRequest::Start {
            action: "test".into(),
            from: "192.0.2.7".into(),
        };
        for (request, json) in [
            (start, r#"{"start":{"action":"test","from":"192.0.2.7"}}"#),
            (AdminRequest::Status, r#""status""#),
        ] {
            assert_eq!(serde_json::to_string(&request).unwrap(), json);
            assert_eq!(serde_json::from_str::<AdminRequest>(json).unwrap(), request);
        }

        let job = Job {
            state: JobState::Done,
            action: Some("test".into()),
            exit_code: Some(0),
            output: "ok".into(),
        };
        let json = r#"{"state":"done","action":"test","exit_code":0,"output":"ok"}"#;
        assert_eq!(serde_json::to_string(&job).unwrap(), json);
        assert_eq!(serde_json::from_str::<Job>(json).unwrap(), job);

        for (state, name) in [
            (JobState::Idle, "idle"),
            (JobState::Running, "running"),
            (JobState::Overdue, "overdue"),
            (JobState::Done, "done"),
            (JobState::Failed, "failed"),
        ] {
            assert_eq!(serde_json::to_value(state).unwrap(), name);
        }
    }
}
