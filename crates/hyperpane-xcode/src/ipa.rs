use crate::bundle::{
    OCCUPIED_REMEDY, OUT_REMEDY, SCRATCH_REMEDY, copy_directory, remove_previous, scratch,
};
use hyperpane_core::{BUNDLE_CONFIG, Error, ErrorKind};
use hyperpane_utils::tool;
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Command,
};

/// The directory an IPA holds the app in.
const PAYLOAD: &str = "Payload";

/// Packages the absolute `bundle` beside it as `<name>.ipa`, a zip archive of
/// `Payload/<name>.app`, replacing an archive that hyperpane packaged there
/// before.
pub fn package(bundle: &Path) -> Result<PathBuf, Error> {
    let app = bundle
        .file_name()
        .expect("a bundle's path ends in its directory name");
    let ipa = bundle.with_extension("ipa");
    remove_previous(&ipa, || packaged(&ipa, app))?;
    let staging = scratch()?;
    copy_directory(bundle, &staging.path().join(PAYLOAD).join(app)).map_err(|error| {
        Error::new(
            ErrorKind::Bundle,
            format!("cannot stage {} for packaging: {error}", bundle.display()),
            SCRATCH_REMEDY,
        )
    })?;
    // `ipa` must be absolute: zip runs in the staging directory.
    tool::capture(
        Command::new("zip")
            .args(["-q", "-r"])
            .arg(&ipa)
            .arg(PAYLOAD)
            .current_dir(staging.path()),
        ErrorKind::Bundle,
        OUT_REMEDY,
    )?;
    Ok(ipa)
}

/// An archive hyperpane packaged holds the app's run configuration.
fn packaged(ipa: &Path, app: &OsStr) -> Result<bool, Error> {
    let listing = tool::capture(
        Command::new("unzip").arg("-Z1").arg(ipa),
        ErrorKind::Bundle,
        OCCUPIED_REMEDY,
    )?;
    let config = format!("{PAYLOAD}/{}/{BUNDLE_CONFIG}", app.to_string_lossy());
    Ok(listing.lines().any(|name| name == config))
}
