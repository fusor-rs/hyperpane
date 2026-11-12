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
mod file;
mod files;
mod haptics;
mod keychain;
mod location;
mod photos;
pub mod push;
mod settings;
mod share;
mod widget;

use dispatch2::DispatchQueue;
use hyperpane_core::{
    Capability, Error, ErrorKind,
    bridge::{self, CallId, Capabilities, NativeCall},
};
use objc2::{MainThreadMarker, rc::Retained};
use objc2_ui_kit::{UIApplication, UIViewController, UIWindowScene};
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
            Capability::Share => share::call(&call),
            Capability::Photos => photos::call(&call),
            Capability::Files => files::call(&call),
        }
    }
}

/// Answers call `id` from a framework's completion handler, which may run on
/// another queue, on the main thread, where the bridge lives.
fn answer_on_main(id: CallId, result: Result<Value, Error>) {
    DispatchQueue::main().exec_async(move || bridge::answer(id, result));
}

/// The view controller that presents a capability's sheet: the topmost one
/// over the root of the key window.
fn presenter(main_thread: MainThreadMarker) -> Result<Retained<UIViewController>, Error> {
    let scenes = UIApplication::sharedApplication(main_thread).connectedScenes();
    // Scenes other than window scenes, such as CarPlay's, show no page.
    let window = scenes
        .iter()
        .find_map(|scene| scene.downcast::<UIWindowScene>().ok()?.keyWindow());
    let mut controller = window
        .and_then(|window| window.rootViewController())
        .ok_or_else(|| {
            Error::new(
                ErrorKind::Capability,
                "the app shows no window to present from",
                "make the call while the page is on screen",
            )
        })?;
    while let Some(presented) = controller.presentedViewController() {
        controller = presented;
    }
    Ok(controller)
}
