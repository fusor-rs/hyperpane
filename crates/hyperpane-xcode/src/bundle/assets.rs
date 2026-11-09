use super::{Bundle, SCRATCH_REMEDY};
use crate::{IosDeclaration, MINIMUM_IOS, declaration::Color, info_plist::INFO_PLIST_FILE};
use hyperpane_core::{Error, ErrorKind};
use hyperpane_utils::tool;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const CATALOG: &str = "Assets.xcassets";
const APP_ICON: &str = "AppIcon";
const ICON_FILE: &str = "icon.png";
/// The named color `UILaunchScreen` shows.
pub(crate) const LAUNCH_BACKGROUND: &str = "LaunchBackground";
const PARTIAL_INFO_PLIST: &str = "partial.plist";
/// The key actool's partial `Info.plist` declares the app icon with.
const ICONS_KEY: &str = "<key>CFBundleIcons</key>";
const PLIST_BUDDY: &str = "/usr/libexec/PlistBuddy";
const ACTOOL_REMEDY: &str = "make `icon` a 1024 by 1024 pixel PNG; compiling the asset catalog \
    with actool was last verified with Xcode 27.1";

impl Bundle<'_> {
    /// Compiles the icon and the launch background that the app declares into
    /// the bundle's `Assets.car` with actool, and merges the keys actool
    /// reports for them into its `Info.plist`.
    pub(super) fn compile_assets(&self) -> Result<(), Error> {
        let ios = &self.app.ios;
        if ios.icon.is_none() && ios.launch_background.is_none() {
            return Ok(());
        }
        let scratch = self.scratch.path();
        let catalog = scratch.join(CATALOG);
        write_catalog(&catalog, ios)?;
        let mut actool = Command::new("xcrun");
        actool
            .args(["actool", "--compile"])
            .arg(&self.path)
            .args([
                "--platform",
                self.platform.sdk(),
                "--minimum-deployment-target",
                MINIMUM_IOS,
            ])
            .args(["--target-device", "iphone", "--target-device", "ipad"])
            .arg("--output-partial-info-plist")
            .arg(scratch.join(PARTIAL_INFO_PLIST));
        if ios.icon.is_some() {
            actool.args(["--app-icon", APP_ICON]);
        }
        tool::capture(actool.arg(&catalog), ErrorKind::Toolchain, ACTOOL_REMEDY)?;
        let partial = fs::read_to_string(scratch.join(PARTIAL_INFO_PLIST)).map_err(|error| {
            Error::new(
                ErrorKind::Toolchain,
                format!("cannot read the Info.plist keys actool wrote: {error}"),
                ACTOOL_REMEDY,
            )
        })?;
        if ios.icon.is_some() && !partial.contains(ICONS_KEY) {
            return Err(Error::new(
                ErrorKind::Toolchain,
                "actool declared no app icon for the bundle's Info.plist",
                ACTOOL_REMEDY,
            ));
        }
        // PlistBuddy runs in the scratch directory; the bundle's path is
        // absolute, or it would create a new Info.plist there.
        tool::capture(
            Command::new(PLIST_BUDDY)
                .args(["-c", &format!("Merge {PARTIAL_INFO_PLIST}")])
                .arg(self.path.join(INFO_PLIST_FILE))
                .current_dir(scratch),
            ErrorKind::Toolchain,
            ACTOOL_REMEDY,
        )
        .map(drop)
    }
}

/// An asset catalog as Xcode lays it out, with the declared icon and color.
fn write_catalog(catalog: &Path, ios: &IosDeclaration) -> Result<(), Error> {
    let info = json!({ "author": "xcode", "version": 1 });
    write_contents(catalog, &json!({ "info": info }))?;
    if let Some(icon) = &ios.icon {
        let set = catalog.join(format!("{APP_ICON}.appiconset"));
        let image = json!({
            "filename": ICON_FILE,
            "idiom": "universal",
            "platform": "ios",
            "size": "1024x1024",
        });
        write_contents(&set, &json!({ "images": [image], "info": info }))?;
        fs::copy(icon, set.join(ICON_FILE)).map_err(|error| {
            Error::new(
                ErrorKind::Configuration,
                format!("cannot read the app icon {}: {error}", icon.display()),
                "set `icon` in [package.metadata.hyperpane.ios] to a PNG file, relative to \
                    Cargo.toml",
            )
        })?;
    }
    if let Some(color) = &ios.launch_background {
        let color = json!({ "color-space": "srgb", "components": components(color) });
        let colors = json!([{ "idiom": "universal", "color": color }]);
        let set = catalog.join(format!("{LAUNCH_BACKGROUND}.colorset"));
        write_contents(&set, &json!({ "colors": colors, "info": info }))?;
    }
    Ok(())
}

/// Asset catalogs accept components in hexadecimal, as Xcode writes them.
fn components(color: &Color) -> Value {
    let hexadecimal = |component: u8| format!("0x{component:02X}");
    json!({
        "red": hexadecimal(color.red),
        "green": hexadecimal(color.green),
        "blue": hexadecimal(color.blue),
        "alpha": "1.000",
    })
}

fn write_contents(directory: &Path, contents: &Value) -> Result<(), Error> {
    fs::create_dir_all(directory)
        .and_then(|()| fs::write(directory.join("Contents.json"), contents.to_string()))
        .map_err(|error| {
            Error::new(
                ErrorKind::Bundle,
                format!("cannot write the {CATALOG} for actool: {error}"),
                SCRATCH_REMEDY,
            )
        })
}
