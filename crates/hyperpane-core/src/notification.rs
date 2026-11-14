use serde::{Deserialize, Serialize};

/// The `Info.plist` key that lists the app's background modes.
pub const BACKGROUND_MODES: &str = "UIBackgroundModes";

/// The background mode in which iOS wakes the app for notifications with
/// `content-available`.
pub const REMOTE_NOTIFICATION_MODE: &str = "remote-notification";

/// A notification category the app declares in
/// `[package.metadata.hyperpane.ios.push]`: the actions iOS offers on a
/// notification whose `aps.category` is its `id`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotificationCategory {
    pub id: String,
    pub actions: Vec<NotificationAction>,
}

/// A button on a notification; with `input`, it asks for a text reply.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotificationAction {
    pub id: String,
    pub title: String,
    /// Brings the app to the foreground; otherwise iOS hands the response to
    /// the app in the background.
    #[serde(default)]
    pub foreground: bool,
    /// Marks an action that deletes or discards something.
    #[serde(default)]
    pub destructive: bool,
    pub input: Option<TextInput>,
}

/// The text field of an action that asks for a reply.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextInput {
    /// The title of the button that sends the text.
    pub button: String,
    #[serde(default)]
    pub placeholder: String,
}
