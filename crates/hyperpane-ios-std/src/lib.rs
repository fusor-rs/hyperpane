//! hyperpane's standard library of native iOS features: one module per
//! capability, holding the bridge calls the page makes and the Objective-C
//! code behind them. Every feature is compiled into the host, and an app opts
//! into each by declaring it; `hyperpane-apple` routes the page's calls and
//! UIKit's callbacks here. Empty on other platforms.
#![cfg(target_os = "ios")]
#![expect(
    unsafe_code,
    reason = "UIKit and its frameworks are reached through objc2, whose unsafe calls live only \
        here and in hyperpane-apple's src/ios/"
)]
// At the crate root: Clippy's `disallowed_macros` ignores lint levels set below it.
#![expect(
    clippy::disallowed_macros,
    reason = "objc2's class and message macros are used only here and in hyperpane-apple's \
        src/ios/"
)]
mod biometrics;
mod clipboard;
mod device;
mod haptics;
mod keychain;
mod location;
pub mod push;
mod settings;
mod widget;

use dispatch2::DispatchQueue;
use hyperpane_core::{
    Capability, Error,
    bridge::{self, CallId, Capabilities, NativeCall},
};
use serde_json::Value;

/// Runs the calls of the capabilities the app declares.
pub struct IosCapabilities {
    declared: Vec<Capability>,
}

impl IosCapabilities {
    pub fn new(declared: Vec<Capability>) -> Self {
        Self { declared }
    }
}

impl Capabilities for IosCapabilities {
    fn call(&self, call: NativeCall) {
        if !self.declared.contains(&call.capability) {
            bridge::answer(call.id, Err(call.undeclared()));
            return;
        }
        match call.capability {
            Capability::Push => push::call(&call),
            Capability::Widget => widget::call(&call),
            Capability::Clipboard => clipboard::call(&call),
            Capability::Haptics => haptics::call(&call),
            Capability::Keychain => keychain::call(&call),
            Capability::Device => device::call(&call),
            Capability::Settings => settings::call(&call),
            Capability::Location => location::call(&call),
            Capability::Biometrics => biometrics::call(&call),
        }
    }
}

/// Answers call `id` from a framework's completion handler, which may run on
/// another queue, on the main thread, where the bridge lives.
fn answer_on_main(id: CallId, result: Result<Value, Error>) {
    DispatchQueue::main().exec_async(move || bridge::answer(id, result));
}
