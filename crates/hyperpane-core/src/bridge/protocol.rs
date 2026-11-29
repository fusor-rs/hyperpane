use crate::{Capability, Error, ErrorKind};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

/// What a page sends with `window.ipc.postMessage(JSON.stringify(message))`.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub(super) enum PageMessage {
    /// A test harness's result. The host prints it and exits successfully.
    Report { report: Value },
    /// `hyperpane.call`; the host answers with a result carrying the same `id`.
    Call {
        id: u64,
        name: String,
        #[serde(default)]
        args: Value,
    },
    /// The page's first `hyperpane.on`: from now on it receives events.
    Listen,
}

/// What the host hands to `window.hyperpane.receive` in the page.
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub(super) enum HostMessage {
    Result {
        id: u64,
        #[serde(flatten)]
        outcome: Outcome,
    },
    Event(Event),
}

#[derive(Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Outcome {
    Ok(Value),
    Error(Error),
}

#[derive(Serialize)]
pub(super) struct Event {
    pub(super) name: &'static str,
    pub(super) data: Value,
}

/// What launched the app, which `app.launch` returns once.
#[derive(Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Launch {
    Url(String),
    Notification(NotificationResponse),
}

/// How the person responded to a notification: `action` is
/// `com.apple.UNNotificationDefaultActionIdentifier` when they tapped it, or
/// the `id` of the action they chose.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationResponse {
    pub action: String,
    pub user_info: Value,
    /// What the person typed, for an action with a text input.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// A call that may be answered later. Each document numbers its calls from 1,
/// so the answer goes only to the document that made the call.
#[derive(Clone, Copy, PartialEq)]
pub struct CallId {
    pub(super) document: u64,
    pub(super) number: u64,
}

/// A call to a capability, which runs natively once the bridge has let go of
/// the page, so that native code may answer at once or later.
pub struct NativeCall {
    pub id: CallId,
    pub capability: Capability,
    pub name: String,
    /// The origin of the page that made the call.
    pub origin: String,
    pub(super) args: Value,
}

impl NativeCall {
    /// The call's arguments; `remedy` names where its capability's calls are listed.
    pub fn arguments<T: DeserializeOwned>(&self, remedy: &str) -> Result<T, Error> {
        T::deserialize(&self.args).map_err(|error| {
            Error::new(
                ErrorKind::Capability,
                format!("{} has invalid arguments: {error}", self.name),
                remedy,
            )
        })
    }

    /// A call its capability does not have; `remedy` names where its calls are listed.
    pub fn unknown(&self, remedy: &str) -> Error {
        Error::new(
            ErrorKind::Capability,
            format!("the host has no call named {:?}", self.name),
            remedy,
        )
    }

    /// A call to a capability the app does not declare.
    pub fn undeclared(&self) -> Error {
        Error::new(
            ErrorKind::Capability,
            format!(
                "{} needs the {} capability, which the app does not declare",
                self.name,
                self.capability.name()
            ),
            format!(
                "declare {} in [package.metadata.hyperpane.ios] and bundle the app again",
                self.capability.declaration()
            ),
        )
    }
}
