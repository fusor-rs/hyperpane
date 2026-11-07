use hyperpane_core::{Error, ErrorKind};
use hyperpane_utils::tool;
use hyperpane_xcode::Signing;
use std::{fs, path::Path, process::Command};

/// Where iOS looks for an app's provisioning profile.
const EMBEDDED_PROFILE: &str = "embedded.mobileprovision";
const SIGN_REMEDY: &str = "list your identities with `security find-identity -v -p codesigning`, \
    or pass --identity - to sign ad hoc";

/// Embeds the provisioning profile in `bundle` and signs it with the
/// `entitlements` plist in its signature, where a device reads them.
pub(super) fn sign(bundle: &Path, signing: &Signing, entitlements: &Path) -> Result<(), Error> {
    if let Some(profile) = &signing.profile {
        fs::copy(profile, bundle.join(EMBEDDED_PROFILE)).map_err(|error| {
            Error::new(
                ErrorKind::Bundle,
                format!("cannot copy {} into the bundle: {error}", profile.display()),
                "pass the path of a .mobileprovision file with --profile",
            )
        })?;
    }
    codesign(bundle, &signing.identity, entitlements)
}

/// Signs `bundle` with `identity` and the `entitlements` plist in its
/// signature. A bundle is signed after the bundles it contains.
pub(super) fn codesign(bundle: &Path, identity: &str, entitlements: &Path) -> Result<(), Error> {
    tool::capture(
        Command::new("codesign")
            .args(["--force", "--sign", identity, "--entitlements"])
            .arg(entitlements)
            .arg(bundle),
        ErrorKind::Toolchain,
        SIGN_REMEDY,
    )
    .map(drop)
}
