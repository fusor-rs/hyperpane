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

#[cfg(target_os = "ios")]
use hyperpane_core::RemoteProxy;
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
        #[cfg(target_os = "ios")]
        Ok(host) => platform::run(host, None),
        #[cfg(target_os = "macos")]
        Ok(host) => platform::run(host),
        Err(error) => error,
    };
    emit(&HostEvent::Error(error));
    ExitCode::FAILURE
}

/// [`start`], for an app whose own host library runs `proxy` for its remote
/// origins: the web view's connections to them go through it, and the
/// page's `proxy.*` calls reach it. Such a library exports `main` itself
/// and calls this from it.
#[cfg(target_os = "ios")]
pub fn start_with(proxy: Box<dyn RemoteProxy>) -> ExitCode {
    let error = match platform::load().and_then(Host::new) {
        Ok(host) => platform::run(host, Some(proxy)),
        Err(error) => error,
    };
    emit(&HostEvent::Error(error));
    ExitCode::FAILURE
}
