use crate::Error;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One line of the host's standard output; `docs/consumption.md` describes
/// each event.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "kebab-case")]
pub enum HostEvent {
    Ready {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        generation: Option<String>,
    },
    Report {
        report: Value,
    },
    Error(Error),
}

pub fn emit(event: &HostEvent) {
    println!(
        "{}",
        serde_json::to_string(event).expect("host events contain only JSON-compatible values")
    );
}
