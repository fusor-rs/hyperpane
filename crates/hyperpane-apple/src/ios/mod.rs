#![expect(
    unsafe_code,
    reason = "UIKit is reached through objc2, whose unsafe calls live only here"
)]
mod app;
mod push;
mod scene;
mod widget;

pub(crate) use app::run;
use hyperpane_core::{
    Capability, Error, RunConfig,
    bridge::{self, Capabilities, NativeCall},
};

pub(crate) fn load() -> Result<RunConfig, Error> {
    RunConfig::in_bundle()
}

/// Runs the calls of the capabilities the app declares.
struct IosCapabilities {
    declared: Vec<Capability>,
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
        }
    }
}
