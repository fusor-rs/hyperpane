use std::{fmt, path::PathBuf};

pub const IOS_SIMULATOR_TARGET: &str = "aarch64-apple-ios-sim";
pub const IOS_DEVICE_TARGET: &str = "aarch64-apple-ios";
/// The oldest iOS a bundle declares; the host is compiled for the same release.
/// fusor states no oldest WebKit: <https://github.com/fusor-rs/fusor/issues/66>
pub const MINIMUM_IOS: &str = "17.0";
pub(crate) const DEVICE_SDK: &str = "iphoneos";
/// The identity that signs ad hoc: a signature no device accepts, which only
/// seals the bundle.
pub const AD_HOC: &str = "-";

/// Where an iOS bundle runs.
pub enum Platform {
    Simulator,
    /// iPhones and iPads, which run only signed apps.
    Device(Signing),
}

/// How a device bundle is signed.
pub struct Signing {
    pub identity: String,
    pub profile: Option<PathBuf>,
}

impl Platform {
    /// The SDK, whose name is also the platform's in `DTPlatformName` and for
    /// actool.
    pub(crate) fn sdk(&self) -> &'static str {
        match self {
            Self::Simulator => "iphonesimulator",
            Self::Device(_) => DEVICE_SDK,
        }
    }

    /// `CFBundleSupportedPlatforms`
    pub(crate) fn supported_platform(&self) -> &'static str {
        match self {
            Self::Simulator => "iPhoneSimulator",
            Self::Device(_) => "iPhoneOS",
        }
    }

    /// What swiftc compiles and links for, at the oldest iOS.
    pub(crate) fn swift_target(&self) -> String {
        match self {
            Self::Simulator => format!("arm64-apple-ios{MINIMUM_IOS}-simulator"),
            Self::Device(_) => format!("arm64-apple-ios{MINIMUM_IOS}"),
        }
    }

    pub fn rust_target(&self) -> &'static str {
        match self {
            Self::Simulator => IOS_SIMULATOR_TARGET,
            Self::Device(_) => IOS_DEVICE_TARGET,
        }
    }
}

impl fmt::Display for Platform {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Simulator => "iOS Simulator",
            Self::Device(_) => "iOS device",
        })
    }
}
