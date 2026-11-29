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
    /// Text on the system pasteboard.
    Clipboard,
    /// Taps and buzzes of the Taptic Engine.
    Haptics,
    /// Strings kept in the app's keychain.
    Keychain,
    /// What the device and the app are.
    Device,
    /// The app's page in the Settings app.
    Settings,
    /// The device's position.
    Location,
    /// Face ID and Touch ID.
    Biometrics,
    /// The share sheet.
    Share,
    /// Images the person picks from their photo library.
    Photos,
    /// Files the person picks with the document picker.
    Files,
    /// Signing in on a web page in a browser sheet that shares Safari's
    /// cookies and passkeys.
    WebAuth,
    /// A proxy that the app's host library runs for the app's remote
    /// origins, which the page configures.
    Proxy,
    /// A key in the Secure Enclave that signs for the calling page's origin,
    /// behind Face ID or Touch ID.
    SigningKey,
    /// The certificates the web view trusts for the app's remote origins,
    /// beside the system's.
    Trust,
}

impl Capability {
    pub const ALL: [Self; 16] = [
        Self::Push,
        Self::Widget,
        Self::Clipboard,
        Self::Haptics,
        Self::Keychain,
        Self::Device,
        Self::Settings,
        Self::Location,
        Self::Biometrics,
        Self::Share,
        Self::Photos,
        Self::Files,
        Self::WebAuth,
        Self::Proxy,
        Self::SigningKey,
        Self::Trust,
    ];

    /// Its name in `ios.capabilities`, for those declared by name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Push => "push",
            Self::Widget => "widget",
            Self::Clipboard => "clipboard",
            Self::Haptics => "haptics",
            Self::Keychain => "keychain",
            Self::Device => "device",
            Self::Settings => "settings",
            Self::Location => "location",
            Self::Biometrics => "biometrics",
            Self::Share => "share",
            Self::Photos => "photos",
            Self::Files => "files",
            Self::WebAuth => "web-auth",
            Self::Proxy => "proxy",
            Self::SigningKey => "signing-key",
            Self::Trust => "trust",
        }
    }

    /// The name that begins the names of its bridge calls, such as
    /// `push.register`.
    fn call_prefix(self) -> &'static str {
        match self {
            Self::WebAuth => "webAuth",
            Self::SigningKey => "signingKey",
            _ => self.name(),
        }
    }

    /// How `[package.metadata.hyperpane.ios]` declares it.
    pub fn declaration(self) -> String {
        match self {
            Self::Widget => r#"widget = { name = "…" }"#.to_owned(),
            Self::Push
            | Self::Clipboard
            | Self::Haptics
            | Self::Keychain
            | Self::Device
            | Self::Settings
            | Self::Location
            | Self::Biometrics
            | Self::Share
            | Self::Photos
            | Self::Files
            | Self::WebAuth
            | Self::Proxy
            | Self::SigningKey
            | Self::Trust => format!(r#"capabilities = ["{}"]"#, self.name()),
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
        Self::ALL
            .into_iter()
            .find(|capability| capability.call_prefix() == prefix)
    }
}

/// The App Group an app shares with its widget.
pub fn app_group(bundle_id: &str) -> String {
    format!("group.{bundle_id}")
}
