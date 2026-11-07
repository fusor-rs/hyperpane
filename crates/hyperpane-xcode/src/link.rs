use crate::{MINIMUM_IOS, Platform};
use hyperpane_core::{Error, ErrorKind};
use hyperpane_utils::tool;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// The `__TEXT` sections the simulator reads an app's entitlements from: the
/// plist, and the same as DER. Apple documents neither; Xcode writes both.
const ENTITLEMENT_SECTIONS: [&str; 2] = ["__entitlements", "__ents_der"];
const LINK_REMEDY: &str = "check swiftc and derq with `hyperpane doctor`; linking with \
    entitlements was last verified with Xcode 27.1";

/// The iOS host: a static library that exports `main`, which the CLI links
/// into each app, and the frameworks and system libraries it needs.
pub struct HostLibrary {
    pub archive: PathBuf,
    pub link_flags: Vec<String>,
}

/// `swiftc` for `platform`, which compiles Swift sources and links them with
/// the libraries given in one step.
pub(crate) fn swiftc(platform: &Platform) -> Command {
    let target = match platform {
        Platform::Simulator => format!("arm64-apple-ios{MINIMUM_IOS}-simulator"),
        Platform::Device(_) => format!("arm64-apple-ios{MINIMUM_IOS}"),
    };
    let mut swiftc = Command::new("xcrun");
    swiftc.args(["--sdk", platform.sdk(), "swiftc", "-target", &target]);
    swiftc
}

/// Runs `swiftc` with its inputs to link `executable` for `platform`. For the
/// simulator, the `entitlements` plist goes into the sections the simulator
/// reads, and the link is checked for both; a device reads them from the code
/// signature instead.
pub(crate) fn link(
    swiftc: &mut Command,
    platform: &Platform,
    entitlements: &Path,
    executable: &Path,
) -> Result<(), Error> {
    swiftc.arg("-o").arg(executable);
    let Platform::Simulator = platform else {
        return tool::capture(swiftc, ErrorKind::Toolchain, LINK_REMEDY).map(drop);
    };
    let files = [entitlements.to_path_buf(), der(entitlements)?];
    for (section, file) in ENTITLEMENT_SECTIONS.into_iter().zip(&files) {
        swiftc
            .args(["-Xlinker", "-sectcreate", "-Xlinker", "__TEXT"])
            .args(["-Xlinker", section, "-Xlinker"])
            .arg(file);
    }
    tool::capture(swiftc, ErrorKind::Toolchain, LINK_REMEDY)?;
    check_sections(executable)
}

/// Writes the `entitlements` plist as DER beside it.
fn der(entitlements: &Path) -> Result<PathBuf, Error> {
    let der = entitlements.with_extension("der");
    tool::capture(
        Command::new("xcrun")
            .args(["derq", "query", "-f", "xml", "-i"])
            .arg(entitlements)
            .arg("-o")
            .arg(&der)
            .arg("--raw"),
        ErrorKind::Toolchain,
        LINK_REMEDY,
    )?;
    if !fs::metadata(&der).is_ok_and(|metadata| metadata.len() > 0) {
        return Err(Error::new(
            ErrorKind::Toolchain,
            "derq wrote no DER entitlements",
            LINK_REMEDY,
        ));
    }
    Ok(der)
}

fn check_sections(executable: &Path) -> Result<(), Error> {
    let load_commands = tool::capture(
        Command::new("otool").arg("-l").arg(executable),
        ErrorKind::Toolchain,
        LINK_REMEDY,
    )?;
    let missing: Vec<_> = ENTITLEMENT_SECTIONS
        .into_iter()
        .filter(|section| {
            let line = format!("sectname {section}");
            !load_commands
                .lines()
                .any(|candidate| candidate.trim() == line)
        })
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    Err(Error::new(
        ErrorKind::Toolchain,
        format!(
            "the linked {} has no {} section",
            executable.display(),
            missing.join(" or ")
        ),
        LINK_REMEDY,
    ))
}
