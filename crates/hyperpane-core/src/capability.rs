use serde::{Deserialize, Serialize};

/// The key of the widget's document in the App Group's defaults: a JSON
/// object with `title` and `body`, which the widget shows.
pub const WIDGET_DOCUMENT_KEY: &str = "hyperpane.widget";

/// A native capability an application declares in
/// `[package.metadata.hyperpane.ios]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Capability {
    /// Notifications from APNs and from the app itself, and the app's badge.
    Push,
    /// A WidgetKit widget that shows what the page writes.
    Widget,
}

impl Capability {
    pub const ALL: [Self; 2] = [Self::Push, Self::Widget];

    /// The name that begins the names of its bridge calls, such as
    /// `push.register`, and, for those declared by name, the name in
    /// `ios.capabilities`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Push => "push",
            Self::Widget => "widget",
        }
    }

    /// How `[package.metadata.hyperpane.ios]` declares it.
    pub fn declaration(self) -> &'static str {
        match self {
            Self::Push => r#"capabilities = ["push"]"#,
            Self::Widget => r#"widget = { name = "…" }"#,
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|capability| capability.name() == name)
    }

    /// The capability a bridge call such as `push.register` belongs to.
    pub(crate) fn of_call(call: &str) -> Option<Self> {
        let (prefix, _) = call.split_once('.')?;
        Self::named(prefix)
    }
}

/// The App Group an app shares with its widget.
pub fn app_group(bundle_id: &str) -> String {
    format!("group.{bundle_id}")
}
