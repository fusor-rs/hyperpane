//! The hyperpane host: shows a fusor publication in WKWebView, in a window on
//! macOS and as the root view of an iOS app, from the same code.
//!
//! The `hyperpane-host` binary prints one JSON object per line on standard
//! output for each event a harness consumes (`ready`, `report`, `error`); see
//! `docs/consumption.md` in the repository.
// Here and not in `apple/mod.rs`: Clippy's `disallowed_macros` ignores lint
// levels set below the crate root.
#![cfg_attr(
    target_os = "ios",
    expect(
        clippy::disallowed_macros,
        reason = "objc2's class and message macros are used only in src/apple/"
    )
)]
#[cfg(target_os = "ios")]
mod apple;
mod bridge;
mod config;
mod error;
mod host;
mod loopback;
#[cfg(target_os = "macos")]
mod macos;
mod publication;

pub use bridge::HostEvent;
pub use config::{
    BUNDLE_CONFIG, Capability, DEFAULT_NAME, RunConfig, Source, WIDGET_DOCUMENT_KEY, app_group,
    read_script,
};
pub use error::{Error, ErrorKind};
pub use publication::{Origin, Publication};

#[cfg(target_os = "ios")]
use apple::ios::run;
use host::Host;
#[cfg(target_os = "macos")]
use macos::run;
use std::process::ExitCode;

/// Loads the run configuration for this platform and runs the host until the
/// window closes. Returns only when the host cannot start.
pub fn start() -> ExitCode {
    let error = match RunConfig::load().and_then(Host::new) {
        Ok(host) => run(host),
        Err(error) => error,
    };
    bridge::emit(&HostEvent::Error(error));
    ExitCode::FAILURE
}
