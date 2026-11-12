#![expect(
    unsafe_code,
    reason = "UIKit is reached through objc2, whose unsafe calls live only here and in \
        hyperpane-ios-std"
)]
mod app;
mod scene;

pub(crate) use app::run;
use hyperpane_core::{Error, RunConfig};

pub(crate) fn load() -> Result<RunConfig, Error> {
    RunConfig::in_bundle()
}
