//! Builds and runs hyperpane's iOS apps with Xcode's tools: the iOS
//! platforms, the `[package.metadata.hyperpane.ios]` declaration, the app
//! bundle with its host linked in, signed and packaged, the simulator and the
//! Xcode checks of `hyperpane doctor`. It prints nothing; it returns results
//! and errors.
mod assets;
mod bundle;
mod checks;
mod declaration;
mod entitlements;
mod info_plist;
pub mod ipa;
mod link;
mod platform;
mod plist;
mod sdk;
mod sign;
mod simulator;
mod widget;

pub use bundle::{App, Bundle};
pub use checks::{CHECKS, Check};
pub use declaration::IosDeclaration;
pub use link::HostLibrary;
pub use platform::{
    AD_HOC, IOS_DEVICE_TARGET, IOS_SIMULATOR_TARGET, MINIMUM_IOS, Platform, Signing,
};
pub use simulator::Simulator;
