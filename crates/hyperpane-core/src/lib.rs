//! The hyperpane host's platform-free core: what it serves from a fusor
//! publication, the bridge to the page, and the run configuration,
//! capabilities, errors and events it shares with the CLI.
//! `hyperpane-apple` runs it on macOS and iOS.
pub mod bridge;
mod capability;
mod config;
mod error;
mod event;
mod host;
mod loopback;
mod notification;
mod origin;
mod proxy;
mod publication;

pub use capability::{Capability, WIDGET_DOCUMENT_KEY, app_group};
pub use config::{BUNDLE_CONFIG, DEFAULT_NAME, HOST_BINARY, RunConfig, Source};
pub use error::{Error, ErrorKind};
pub use event::{HostEvent, emit};
pub use host::{FirstPage, Host, SCHEME};
pub use notification::{
    BACKGROUND_MODES, NotificationAction, NotificationCategory, REMOTE_NOTIFICATION_MODE, TextInput,
};
pub use origin::{AppOrigins, RemoteOrigin};
pub use proxy::{ProxyAnswer, ProxyEndpoint, RemoteProxy};
pub use publication::Publication;
