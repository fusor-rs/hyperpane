use crate::{
    host::{HostLibrary, MINIMUM_IOS},
    tool,
};
use hyperpane_shell::{Error, ErrorKind};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// The `__TEXT` sections the simulator reads an app's entitlements from: the
/// plist, and the same as DER. Apple documents neither; Xcode writes both.
const ENTITLEMENT_SECTIONS: [&str; 2] = ["__entitlements", "__ents_der"];
const LINK_REMEDY: &str = "check swiftc and derq with `hyperpane doctor`; linking the host \
    with entitlements was last verified with Xcode 27.1";
const SCRATCH_REMEDY: &str = "check that the system's temporary directory is writable";

/// Links `library` into `executable` for the iOS Simulator, with the
/// `entitlements` plist in the sections the simulator reads, and checks that
/// both sections are there. `swiftc` links, so that Swift sources can join the
/// same link.
pub(super) fn link(
    library: &HostLibrary,
    entitlements: &str,
    executable: &Path,
) -> Result<(), Error> {
    let scratch = tempfile::tempdir().map_err(|error| {
        Error::new(
            ErrorKind::Bundle,
            format!("cannot create a directory for the entitlements: {error}"),
            SCRATCH_REMEDY,
        )
    })?;
    let contents = entitlement_files(scratch.path(), entitlements)?;
    let mut swiftc = Command::new("xcrun");
    swiftc
        .args(["--sdk", "iphonesimulator", "swiftc", "-target"])
        .arg(format!("arm64-apple-ios{MINIMUM_IOS}-simulator"))
        .arg(&library.archive)
        .args(&library.link_flags);
    for (section, file) in ENTITLEMENT_SECTIONS.into_iter().zip(&contents) {
        swiftc
            .args(["-Xlinker", "-sectcreate", "-Xlinker", "__TEXT"])
            .args(["-Xlinker", section, "-Xlinker"])
            .arg(file);
    }
    tool::capture(
        swiftc.arg("-o").arg(executable),
        ErrorKind::Toolchain,
        LINK_REMEDY,
    )?;
    check_sections(executable)
}

/// Writes `entitlements` into `directory` as a plist and as DER, in the order
/// of [`ENTITLEMENT_SECTIONS`].
fn entitlement_files(directory: &Path, entitlements: &str) -> Result<[PathBuf; 2], Error> {
    let plist = directory.join("entitlements.plist");
    let der = directory.join("entitlements.der");
    fs::write(&plist, entitlements).map_err(|error| {
        Error::new(
            ErrorKind::Bundle,
            format!("cannot write {}: {error}", plist.display()),
            SCRATCH_REMEDY,
        )
    })?;
    tool::capture(
        Command::new("xcrun")
            .args(["derq", "query", "-f", "xml", "-i"])
            .arg(&plist)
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
    Ok([plist, der])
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
