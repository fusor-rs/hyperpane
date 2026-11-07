use crate::tool;
use clap::Args;
use hyperpane_shell::{Error, ErrorKind};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// The identity that signs ad hoc: a signature no device accepts, which only
/// seals the bundle.
const AD_HOC: &str = "-";
/// Where iOS looks for an app's provisioning profile.
const EMBEDDED_PROFILE: &str = "embedded.mobileprovision";
const SIGN_REMEDY: &str = "list your identities with `security find-identity -v -p codesigning`, \
    or pass --identity - to sign ad hoc";

/// How a device bundle is signed.
#[derive(Args)]
pub(crate) struct Signing {
    /// The code-signing identity for --device, by name or SHA-1 hash; `-`
    /// signs ad hoc, which no device installs
    #[arg(long, requires = "device", default_value = AD_HOC)]
    pub(super) identity: String,
    /// The provisioning profile to embed in a --device bundle
    #[arg(long, requires = "device")]
    pub(super) profile: Option<PathBuf>,
}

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
