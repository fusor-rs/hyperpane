//! The hyperpane host on Apple platforms: shows what `hyperpane-core` serves
//! in WKWebView, in a window on macOS and as the root view of an iOS app.
//!
//! The `hyperpane-host` binary prints one JSON object per line on standard
//! output for each event a harness consumes (`ready`, `report`, `error`); see
//! `docs/consumption.md` in the repository.
// Here and not in `ios/mod.rs`: Clippy's `disallowed_macros` ignores lint
// levels set below the crate root.
#![cfg_attr(
    target_os = "ios",
    expect(
        clippy::disallowed_macros,
        reason = "objc2's class and message macros are used only in src/ios/"
    )
)]
#[cfg(target_os = "ios")]
mod ios;
#[cfg(target_os = "macos")]
mod macos;
mod webview;

use hyperpane_core::{Host, HostEvent, emit};
#[cfg(target_os = "ios")]
use ios as platform;
#[cfg(target_os = "macos")]
use macos as platform;
use std::process::ExitCode;

/// Loads the run configuration for this platform and runs the host until the
/// window closes. Returns only when the host cannot start.
pub fn start() -> ExitCode {
    let error = match platform::load().and_then(Host::new) {
        Ok(host) => platform::run(host),
        Err(error) => error,
    };
    emit(&HostEvent::Error(error));
    ExitCode::FAILURE
}
