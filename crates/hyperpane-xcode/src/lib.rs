//! Builds and runs hyperpane's iOS apps with Xcode's tools: the iOS
//! platforms, the `[package.metadata.hyperpane.ios]` declaration and the
//! simulator. It prints nothing; it returns results and errors.
mod declaration;
mod platform;
mod simulator;

pub use declaration::{Color, IosDeclaration, Usage, Widget};
pub use platform::{
    AD_HOC, DEVICE_SDK, IOS_DEVICE_TARGET, IOS_SIMULATOR_TARGET, MINIMUM_IOS, Platform, Signing,
};
pub use simulator::Simulator;
