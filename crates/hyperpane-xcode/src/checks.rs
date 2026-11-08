use crate::{MINIMUM_IOS, platform::DEVICE_SDK, sdk, simulator::simctl};
use hyperpane_utils::{tool::output, version::at_least};
use serde::Deserialize;
use std::process::Command;

/// The oldest Xcode hyperpane is tested with.
const MINIMUM_XCODE: &[u32] = &[27];
const XCODE_DEVELOPER_SUFFIX: &str = ".app/Contents/Developer";
const SELECT_XCODE: &str = "sudo xcode-select -s /Applications/Xcode.app/Contents/Developer";
const DOWNLOAD_IOS: &str = "xcodebuild -downloadPlatform iOS";
/// The tools that link the iOS host into each app.
const LINK_TOOLS: [&str; 2] = ["swiftc", "derq"];

/// One line of `hyperpane doctor`: what it checks, how, and the command that
/// fixes a failure.
pub struct Check {
    pub name: &'static str,
    pub probe: fn() -> Result<String, String>,
    pub remedy: &'static str,
}

/// The Xcode setup that building and running iOS apps needs.
pub const CHECKS: [Check; 7] = [
    Check {
        name: "Xcode developer directory",
        probe: developer_directory,
        remedy: SELECT_XCODE,
    },
    Check {
        name: "Xcode license",
        probe: license,
        remedy: "sudo xcodebuild -license accept",
    },
    Check {
        name: "Xcode version",
        probe: xcode_version,
        remedy: "install Xcode 27 or later from the App Store, then run `sudo xcode-select -s /Applications/Xcode.app/Contents/Developer`",
    },
    Check {
        name: "Xcode command-line tools",
        probe: link_tools,
        remedy: SELECT_XCODE,
    },
    Check {
        name: "iOS Simulator runtime",
        probe: simulator_runtime,
        remedy: DOWNLOAD_IOS,
    },
    Check {
        name: "iOS device SDK",
        probe: device_sdk,
        remedy: DOWNLOAD_IOS,
    },
    Check {
        name: "Code-signing identity",
        probe: signing_identities,
        remedy: "run `security find-identity -v -p codesigning` to see why it fails",
    },
];

#[derive(Deserialize)]
struct RuntimeList {
    runtimes: Vec<Runtime>,
}

#[derive(Deserialize)]
struct Runtime {
    name: String,
    platform: String,
}

fn developer_directory() -> Result<String, String> {
    let directory = output(Command::new("xcode-select").arg("-p"))?;
    if directory.ends_with(XCODE_DEVELOPER_SUFFIX) {
        return Ok(directory);
    }
    Err(format!("{directory} is not inside Xcode.app"))
}

fn license() -> Result<String, String> {
    output(Command::new("xcodebuild").args(["-license", "check"])).map(|_| "accepted".into())
}

fn xcode_version() -> Result<String, String> {
    let description = sdk::xcodebuild_version().map_err(|error| error.message)?;
    // Empty output has no first line; `at_least` reports it as unreadable.
    let release = description.trim().lines().next().unwrap_or_default();
    at_least(release, MINIMUM_XCODE)
}

fn link_tools() -> Result<String, String> {
    let paths = LINK_TOOLS
        .into_iter()
        .map(|tool| output(Command::new("xcrun").args(["--find", tool])))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(paths.join(", "))
}

fn simulator_runtime() -> Result<String, String> {
    let listing = output(&mut simctl(&["list", "runtimes", "available", "--json"]))?;
    let list: RuntimeList = serde_json::from_str(&listing).map_err(|error| error.to_string())?;
    let names: Vec<_> = list
        .runtimes
        .into_iter()
        .filter(|runtime| runtime.platform == "iOS")
        .map(|runtime| runtime.name)
        .collect();
    if names.is_empty() {
        return Err("no iOS runtime is installed".into());
    }
    Ok(format!(
        "{} (apps require iOS {MINIMUM_IOS})",
        names.join(", ")
    ))
}

fn device_sdk() -> Result<String, String> {
    let version = sdk::show(DEVICE_SDK, "--show-sdk-version").map_err(|error| error.message)?;
    Ok(format!("{DEVICE_SDK}{}", version.trim()))
}

/// Not a failure without one: the simulator needs none, and `bundle --device`
/// signs ad hoc.
fn signing_identities() -> Result<String, String> {
    let listing =
        output(Command::new("security").args(["find-identity", "-v", "-p", "codesigning"]))?;
    let names: Vec<_> = listing
        .lines()
        .filter_map(|line| line.split('"').nth(1))
        .collect();
    if names.is_empty() {
        return Ok("none, so device bundles are signed ad hoc and install on no device".into());
    }
    Ok(names.join(", "))
}
