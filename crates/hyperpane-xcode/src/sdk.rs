use crate::Platform;
use hyperpane_core::{Error, ErrorKind};
use hyperpane_utils::{tool, version::Version};
use std::process::Command;

const SDK_REMEDY: &str = "install Xcode with the iOS platform; `hyperpane doctor` checks the setup";

/// The SDK and the Xcode a bundle is built with, which Xcode records in the
/// `DT*` keys of `Info.plist` and App Store Connect checks.
pub(crate) struct Sdk {
    pub(crate) version: String,
    pub(crate) build: String,
    /// Xcode's version as `DTXcode` holds it: `2710` for Xcode 27.1.
    pub(crate) xcode: String,
    pub(crate) xcode_build: String,
}

impl Sdk {
    pub(crate) fn installed(platform: &Platform) -> Result<Self, Error> {
        let version = show(platform.sdk(), "--show-sdk-version")?;
        let build = show(platform.sdk(), "--show-sdk-build-version")?;
        Self::read(&version, &build, &xcodebuild_version()?)
    }

    /// From what `xcrun --show-sdk-version`, `xcrun --show-sdk-build-version`
    /// and `xcodebuild -version` print.
    pub(crate) fn read(version: &str, build: &str, xcodebuild: &str) -> Result<Self, Error> {
        let mut lines = xcodebuild.lines();
        let xcode = lines
            .next()
            .and_then(|line| line.strip_prefix("Xcode "))
            .and_then(xcode_number);
        let xcode_build = lines
            .next()
            .and_then(|line| line.strip_prefix("Build version "));
        let (Some(xcode), Some(xcode_build)) = (xcode, xcode_build) else {
            return Err(Error::new(
                ErrorKind::Toolchain,
                format!("cannot read Xcode's version from {xcodebuild:?}"),
                SDK_REMEDY,
            ));
        };
        Ok(Self {
            version: version.trim().to_owned(),
            build: build.trim().to_owned(),
            xcode,
            xcode_build: xcode_build.trim().to_owned(),
        })
    }
}

pub(crate) fn show(sdk: &str, option: &str) -> Result<String, Error> {
    tool::capture(
        Command::new("xcrun").args(["--sdk", sdk, option]),
        ErrorKind::Toolchain,
        SDK_REMEDY,
    )
}

pub(crate) fn xcodebuild_version() -> Result<String, Error> {
    tool::capture(
        Command::new("xcodebuild").arg("-version"),
        ErrorKind::Toolchain,
        SDK_REMEDY,
    )
}

/// Two digits of the major version, then one each of the minor and the patch:
/// `27.1` is `2710`.
fn xcode_number(version: &str) -> Option<String> {
    let version: Result<Version, _> = version.trim().parse();
    match version.as_ref().map(Version::numbers) {
        Ok([major]) => Some(format!("{major:02}00")),
        Ok([major, minor]) => Some(format!("{major:02}{minor}0")),
        Ok([major, minor, patch]) => Some(format!("{major:02}{minor}{patch}")),
        _ => None,
    }
}
