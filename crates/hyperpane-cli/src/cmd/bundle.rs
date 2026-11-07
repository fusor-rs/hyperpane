mod assets;
mod ipa;
mod link;
mod sign;
mod widget;

use super::{App, AppOptions};
use crate::{
    host::{self, HOST_BINARY, IOS_DEVICE_TARGET, IOS_SIMULATOR_TARGET, MINIMUM_IOS},
    project::{IosDeclaration, Project},
    report, tool,
};
use clap::Args;
use hyperpane_shell::{
    BUNDLE_CONFIG, Capability, Error, ErrorKind, Publication, RunConfig, Source, app_group,
    read_script,
};
use sign::Signing;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::TempDir;

/// Where the host finds the publication, relative to the bundle.
const BUNDLE_PUBLICATION: &str = "publication";
const INFO_PLIST_FILE: &str = "Info.plist";
const PACKAGE_TYPE: &str = "APPL????";
const APP_VERSION: &str = "1.0";
const BUILD_NUMBER: &str = "1";
const PLIST_INDENT: &str = "  ";
const PRIVACY_MANIFEST_FILE: &str = "PrivacyInfo.xcprivacy";
/// The reasons for the APIs Rust's standard library calls that Apple requires
/// a reason for: file timestamps and the system boot time.
const PRIVACY_MANIFEST: &str = include_str!("bundle/PrivacyInfo.xcprivacy");
const ENTITLEMENTS_FILE: &str = "entitlements.plist";
pub(super) const DEVICE_SDK: &str = "iphoneos";
const SDK_REMEDY: &str = "install Xcode with the iOS platform; `hyperpane doctor` checks the setup";
const OUT_REMEDY: &str = "check that the output directory is writable and has free space";
const OCCUPIED_REMEDY: &str = "choose another --out directory or --name";
const SCRATCH_REMEDY: &str = "check that the system's temporary directory is writable";
/// The APNs environment an app without a provisioning profile registers with.
const APS_ENVIRONMENT: &str = "development";

#[derive(Args)]
pub(crate) struct Bundle {
    #[command(flatten)]
    project: Project,
    /// Bundle for iOS: the iOS Simulator, or devices with --device
    #[arg(long, required = true)]
    ios: bool,
    /// Bundle for iPhone and iPad devices, signed with --identity
    #[arg(long)]
    device: bool,
    #[command(flatten)]
    signing: Signing,
    /// Also package the device bundle as <name>.ipa, for distribution
    #[arg(long, requires = "device")]
    ipa: bool,
    /// The directory that receives <name>.app
    #[arg(long)]
    out: PathBuf,
    #[command(flatten)]
    app: AppOptions,
}

impl Bundle {
    pub(super) fn run(self) -> Result<(), Error> {
        let platform = if self.device {
            IosPlatform::Device(self.signing)
        } else {
            IosPlatform::Simulator
        };
        report::banner(&format!("{} bundle", platform.description()));
        let (dist, declaration) = self.project.built()?;
        let app = self.app.declared(declaration);
        let bundle = ios(&dist, &app, &platform, &self.out)?;
        report::field("Bundle", &bundle.display().to_string());
        if self.ipa {
            let packaging = report::step(&format!("Packaging {}.ipa", app.name));
            let ipa = ipa::package(&bundle)?;
            packaging.done(&format!("Packaged {}.ipa", app.name));
            report::field("IPA", &ipa.display().to_string());
        }
        Ok(())
    }
}

/// Where an iOS bundle runs.
pub(super) enum IosPlatform {
    Simulator,
    /// iPhones and iPads, which run only signed apps.
    Device(Signing),
}

impl IosPlatform {
    fn description(&self) -> &'static str {
        match self {
            Self::Simulator => "iOS Simulator",
            Self::Device(_) => "iOS device",
        }
    }

    /// The SDK, whose name is also the platform's in `DTPlatformName` and for
    /// actool.
    fn sdk(&self) -> &'static str {
        match self {
            Self::Simulator => "iphonesimulator",
            Self::Device(_) => DEVICE_SDK,
        }
    }

    /// `CFBundleSupportedPlatforms`
    fn supported_platform(&self) -> &'static str {
        match self {
            Self::Simulator => "iPhoneSimulator",
            Self::Device(_) => "iPhoneOS",
        }
    }

    fn rust_target(&self) -> &'static str {
        match self {
            Self::Simulator => IOS_SIMULATOR_TARGET,
            Self::Device(_) => IOS_DEVICE_TARGET,
        }
    }
}

/// Assembles `<name>.app` in `out` from `dist`, the directory `fusor build`
/// wrote, replacing an app that hyperpane assembled there before, links the
/// host for `platform` into it and, for a device, signs it. Returns the
/// bundle's absolute path.
pub(super) fn ios(
    dist: &Path,
    app: &App,
    platform: &IosPlatform,
    out: &Path,
) -> Result<PathBuf, Error> {
    Publication::open(dist)?;
    validate(app)?;
    let out = validate_out(dist, out)?;
    let config = run_config(app)?;
    let target = platform.rust_target();
    let library = host::library(app.host_binary.as_deref(), target)?;
    let info = info_plist(app, platform, &Sdk::installed(platform)?);
    let bundle = out.join(format!("{}.app", app.name));
    let scratch = scratch()?;
    let assembling = report::step(&format!("Assembling {}.app", app.name));
    remove_previous(&bundle, || Ok(bundle.join(BUNDLE_CONFIG).is_file()))?;
    write_bundle(&bundle, &info, &config, dist).map_err(|error| {
        Error::new(
            ErrorKind::Bundle,
            format!("cannot write {}: {error}", bundle.display()),
            OUT_REMEDY,
        )
    })?;
    assets::compile(&bundle, &app.ios, platform.sdk())?;
    widget::build(&bundle, app, platform, scratch.path())?;
    assembling.done(&format!("Assembled {}.app", app.name));
    let linking = report::step(&format!("Linking {HOST_BINARY} for {target}"));
    let entitlements = write_scratch(
        scratch.path(),
        ENTITLEMENTS_FILE,
        &entitlements(&app.bundle_id, &app.ios.declared_capabilities()),
    )?;
    let mut swiftc = link::swiftc(platform);
    swiftc.arg(&library.archive).args(&library.link_flags);
    widget::link_reload(&mut swiftc, app, scratch.path())?;
    link::link(
        &mut swiftc,
        platform,
        &entitlements,
        &bundle.join(HOST_BINARY),
    )?;
    linking.done(&format!("Linked {HOST_BINARY}"));
    if let IosPlatform::Device(signing) = platform {
        let signing_step = report::step(&format!("Signing {}.app", app.name));
        sign::sign(&bundle, signing, &entitlements)?;
        signing_step.done(&format!("Signed {}.app", app.name));
    }
    Ok(bundle)
}

/// What the bundle's `hyperpane.json` holds.
fn run_config(app: &App) -> Result<RunConfig, Error> {
    Ok(RunConfig {
        source: Source::Publication(BUNDLE_PUBLICATION.into()),
        name: app.name.clone(),
        scripts: app
            .scripts
            .iter()
            .map(|path| read_script(path))
            .collect::<Result<_, _>>()?,
        capabilities: app.ios.declared_capabilities(),
    })
}

fn write_bundle(bundle: &Path, info: &str, config: &RunConfig, dist: &Path) -> io::Result<()> {
    fs::create_dir_all(bundle)?;
    fs::write(bundle.join(INFO_PLIST_FILE), info)?;
    fs::write(bundle.join("PkgInfo"), PACKAGE_TYPE)?;
    fs::write(bundle.join(PRIVACY_MANIFEST_FILE), PRIVACY_MANIFEST)?;
    fs::write(
        bundle.join(BUNDLE_CONFIG),
        serde_json::to_vec_pretty(config)?,
    )?;
    copy_directory(dist, &bundle.join(BUNDLE_PUBLICATION))
}

/// The name becomes the bundle's directory name. Apple allows letters,
/// digits, hyphens and periods in a bundle identifier.
fn validate(app: &App) -> Result<(), Error> {
    if app.name.is_empty() || app.name.contains('/') {
        return Err(Error::new(
            ErrorKind::Bundle,
            format!("{:?} cannot name an app bundle", app.name),
            "use a name without slashes, in --name or in [package.metadata.hyperpane]",
        ));
    }
    let bundle_id_valid = !app.bundle_id.is_empty()
        && app
            .bundle_id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '.'));
    if bundle_id_valid {
        return Ok(());
    }
    Err(Error::new(
        ErrorKind::Bundle,
        format!("{:?} is not a valid bundle identifier", app.bundle_id),
        "use reverse-DNS letters, digits, hyphens and periods, such as build.fusor.example",
    ))
}

/// The bundle copies `dist`, so a bundle written inside it would copy itself
/// without end. Returns `out` as an absolute path.
fn validate_out(dist: &Path, out: &Path) -> Result<PathBuf, Error> {
    let resolve = |path: &Path| {
        fs::create_dir_all(path)
            .and_then(|()| path.canonicalize())
            .map_err(|error| {
                Error::new(
                    ErrorKind::Bundle,
                    format!("cannot use {}: {error}", path.display()),
                    "pass a writable --out directory",
                )
            })
    };
    let resolved = resolve(out)?;
    if !resolved.starts_with(resolve(dist)?) {
        return Ok(resolved);
    }
    Err(Error::new(
        ErrorKind::Bundle,
        format!(
            "{} is inside {}, which the bundle copies",
            out.display(),
            dist.display()
        ),
        "pass an --out directory outside the directory that `fusor build` wrote",
    ))
}

/// Removes the bundle or IPA at `path` if `written_by_hyperpane` says that
/// hyperpane wrote it, and refuses to remove anything else.
fn remove_previous(
    path: &Path,
    written_by_hyperpane: impl FnOnce() -> Result<bool, Error>,
) -> Result<(), Error> {
    if !path.exists() {
        return Ok(());
    }
    if !written_by_hyperpane()? {
        return Err(Error::new(
            ErrorKind::Bundle,
            format!("{} exists and was not written by hyperpane", path.display()),
            OCCUPIED_REMEDY,
        ));
    }
    let removed = if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    removed.map_err(|error| {
        Error::new(
            ErrorKind::Bundle,
            format!("cannot replace {}: {error}", path.display()),
            "remove it and try again",
        )
    })
}

fn scratch() -> Result<TempDir, Error> {
    tempfile::tempdir().map_err(|error| {
        Error::new(
            ErrorKind::Bundle,
            format!("cannot create a temporary directory: {error}"),
            SCRATCH_REMEDY,
        )
    })
}

/// Writes `contents` to `file` in the scratch `directory`, where a tool
/// reads it.
fn write_scratch(directory: &Path, file: &str, contents: &str) -> Result<PathBuf, Error> {
    let path = directory.join(file);
    fs::write(&path, contents).map_err(|error| {
        Error::new(
            ErrorKind::Bundle,
            format!("cannot write {}: {error}", path.display()),
            SCRATCH_REMEDY,
        )
    })?;
    Ok(path)
}

/// The SDK and the Xcode a bundle is built with, which Xcode records in the
/// `DT*` keys of `Info.plist` and App Store Connect checks.
struct Sdk {
    version: String,
    build: String,
    /// Xcode's version as `DTXcode` holds it: `2710` for Xcode 27.1.
    xcode: String,
    xcode_build: String,
}

impl Sdk {
    fn installed(platform: &IosPlatform) -> Result<Self, Error> {
        let show = |option: &str| {
            tool::capture(
                Command::new("xcrun").args(["--sdk", platform.sdk(), option]),
                ErrorKind::Toolchain,
                SDK_REMEDY,
            )
        };
        let version = show("--show-sdk-version")?;
        let build = show("--show-sdk-build-version")?;
        let xcodebuild = tool::capture(
            Command::new("xcodebuild").arg("-version"),
            ErrorKind::Toolchain,
            SDK_REMEDY,
        )?;
        Self::read(&version, &build, &xcodebuild)
    }

    /// From what `xcrun --show-sdk-version`, `xcrun --show-sdk-build-version`
    /// and `xcodebuild -version` print.
    fn read(version: &str, build: &str, xcodebuild: &str) -> Result<Self, Error> {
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

/// Two digits of the major version, then one each of the minor and the patch:
/// `27.1` is `2710`.
fn xcode_number(version: &str) -> Option<String> {
    let parts: Result<Vec<u32>, _> = version.trim().split('.').map(str::parse).collect();
    match parts.as_deref() {
        Ok([major]) => Some(format!("{major:02}00")),
        Ok([major, minor]) => Some(format!("{major:02}{minor}0")),
        Ok([major, minor, patch]) => Some(format!("{major:02}{minor}{patch}")),
        _ => None,
    }
}

const INFO_PLIST: &str = include_str!("bundle/Info.plist");

fn info_plist(app: &App, platform: &IosPlatform, sdk: &Sdk) -> String {
    let name = escape_xml(&app.name);
    let launch_screen = plist_value(&launch_screen(&app.ios), 1);
    let declared = plist_entries(&declared_keys(&app.ios), 1);
    let values = [
        ("{{bundle_id}}", app.bundle_id.as_str()),
        ("{{executable}}", HOST_BINARY),
        ("{{name}}", &name),
        ("{{app_version}}", APP_VERSION),
        ("{{build_number}}", BUILD_NUMBER),
        ("{{minimum_ios}}", MINIMUM_IOS),
        ("{{supported_platform}}", platform.supported_platform()),
        ("{{sdk}}", platform.sdk()),
        ("{{sdk_version}}", &sdk.version),
        ("{{sdk_build}}", &sdk.build),
        ("{{xcode}}", &sdk.xcode),
        ("{{xcode_build}}", &sdk.xcode_build),
        ("{{launch_screen}}", &launch_screen),
        ("{{declared}}", &declared),
    ];
    fill(INFO_PLIST, &values)
}

/// `template` with each placeholder replaced by its value.
fn fill(template: &str, values: &[(&str, &str)]) -> String {
    values
        .iter()
        .fold(template.to_owned(), |filled, (placeholder, value)| {
            filled.replace(placeholder, value)
        })
}

const ENTITLEMENTS_PLIST: &str = include_str!("bundle/entitlements.plist");

/// What the simulator grants the app: the keys Xcode adds from the simulator
/// SDK's `Entitlements.plist` when there is no team, and one per capability.
fn entitlements(bundle_id: &str, capabilities: &[Capability]) -> String {
    let mut entries = vec![
        (
            "application-identifier",
            PlistValue::String(bundle_id.into()),
        ),
        (
            "keychain-access-groups",
            PlistValue::Array(vec![PlistValue::String(bundle_id.into())]),
        ),
    ];
    entries.extend(capabilities.iter().map(|capability| match capability {
        Capability::Push => (
            "aps-environment",
            PlistValue::String(APS_ENVIRONMENT.into()),
        ),
        Capability::Widget => app_group_entitlement(bundle_id),
    }));
    entitlements_plist(&entries)
}

/// The App Group that the app `bundle_id` shares with its widget.
fn app_group_entitlement(bundle_id: &str) -> (&'static str, PlistValue) {
    let group = PlistValue::String(app_group(bundle_id));
    (
        "com.apple.security.application-groups",
        PlistValue::Array(vec![group]),
    )
}

fn entitlements_plist(entries: &[(&str, PlistValue)]) -> String {
    ENTITLEMENTS_PLIST.replace("{{entitlements}}", &plist_entries(entries, 1))
}

/// A value in the part of a plist that hyperpane generates.
enum PlistValue {
    String(String),
    Array(Vec<PlistValue>),
    Dict(Vec<(&'static str, PlistValue)>),
}

/// `UILaunchScreen` must be present, even empty, or iOS shows the app in a
/// 320 by 480 point compatibility window. Empty, it shows the system
/// background.
fn launch_screen(ios: &IosDeclaration) -> PlistValue {
    let color = ios.launch_background.as_ref().map(|_| {
        let name = PlistValue::String(assets::LAUNCH_BACKGROUND.into());
        ("UIColorName", name)
    });
    PlistValue::Dict(color.into_iter().collect())
}

/// The URL schemes and usage descriptions from `[package.metadata.hyperpane.ios]`.
fn declared_keys(ios: &IosDeclaration) -> Vec<(&'static str, PlistValue)> {
    let mut keys = Vec::new();
    if !ios.url_schemes.is_empty() {
        let schemes = ios.url_schemes.iter().cloned().map(PlistValue::String);
        let url_type = PlistValue::Dict(vec![(
            "CFBundleURLSchemes",
            PlistValue::Array(schemes.collect()),
        )]);
        keys.push(("CFBundleURLTypes", PlistValue::Array(vec![url_type])));
    }
    let descriptions = ios
        .usage
        .iter()
        .map(|(usage, description)| (usage.info_key(), PlistValue::String(description.clone())));
    keys.extend(descriptions);
    keys
}

/// One line per element, indented by `depth`.
fn plist_entries(entries: &[(&str, PlistValue)], depth: usize) -> String {
    let indent = PLIST_INDENT.repeat(depth);
    entries
        .iter()
        .map(|(key, value)| format!("{indent}<key>{key}</key>\n{}", plist_value(value, depth)))
        .collect()
}

fn plist_value(value: &PlistValue, depth: usize) -> String {
    let indent = PLIST_INDENT.repeat(depth);
    match value {
        PlistValue::String(text) => format!("{indent}<string>{}</string>\n", escape_xml(text)),
        PlistValue::Array(items) => {
            let items: String = items
                .iter()
                .map(|item| plist_value(item, depth + 1))
                .collect();
            format!("{indent}<array>\n{items}{indent}</array>\n")
        }
        PlistValue::Dict(entries) => {
            let entries = plist_entries(entries, depth + 1);
            format!("{indent}<dict>\n{entries}{indent}</dict>\n")
        }
    }
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn copy_directory(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_directory(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        App, IosPlatform, Sdk, Signing, declared_keys, entitlements, info_plist, plist_entries,
        run_config, widget,
    };
    use crate::project::{Declaration, IosDeclaration, Widget, declaration};
    use hyperpane_shell::{Capability, Error, ErrorKind};
    use serde_json::{Value, json};
    use std::{fs, path::Path, process::Command};

    /// The `Info.plist` entries and the `hyperpane.json` capabilities.
    fn bundle_keys(declared: Declaration) -> (String, Value) {
        let app = App {
            name: "Orders".into(),
            bundle_id: "com.example.orders".into(),
            scripts: Vec::new(),
            host_binary: None,
            ios: declared.ios,
        };
        let config = serde_json::to_value(run_config(&app).unwrap()).unwrap();
        let keys = plist_entries(&declared_keys(&app.ios), 1);
        (keys, config["capabilities"].clone())
    }

    #[test]
    fn hyperpane_metadata_maps_to_bundle_keys() {
        let orders = json!({
            "name": "Orders",
            "bundle-id": "com.example.orders",
            "ios": {
                "capabilities": ["push"],
                "url-schemes": ["orders"],
                "usage": { "location": "Shows the stores near you.", "camera": "Scans receipts." },
            },
        });
        let orders_keys = concat!(
            "  <key>CFBundleURLTypes</key>\n",
            "  <array>\n",
            "    <dict>\n",
            "      <key>CFBundleURLSchemes</key>\n",
            "      <array>\n",
            "        <string>orders</string>\n",
            "      </array>\n",
            "    </dict>\n",
            "  </array>\n",
            "  <key>NSCameraUsageDescription</key>\n",
            "  <string>Scans receipts.</string>\n",
            "  <key>NSLocationWhenInUseUsageDescription</key>\n",
            "  <string>Shows the stores near you.</string>\n",
        );
        let unknown_usage = Error::new(
            ErrorKind::Configuration,
            "[package.metadata.hyperpane] in /orders/Cargo.toml is invalid: \
                unknown variant `contacts`, expected one of \
                `camera`, `microphone`, `location`, `face-id`, `photo-library-add`",
            "correct it as docs/ios.md describes under \"Declaring the app\"",
        );
        let contacts = json!({ "ios": { "usage": { "contacts": "Finds your friends." } } });
        let unknown_capability = |name: &str| {
            Error::new(
                ErrorKind::Configuration,
                format!(
                    "[package.metadata.hyperpane] in /orders/Cargo.toml declares the unknown \
                        capability \"{name}\""
                ),
                "declare each capability in [package.metadata.hyperpane.ios] as one of: \
                    capabilities = [\"push\"], widget = { name = \"…\" }",
            )
        };
        let camera = json!({ "ios": { "capabilities": ["camera"] } });
        let listed_widget = json!({ "ios": { "capabilities": ["widget"] } });
        for (metadata, expected) in [
            (None, Ok(("", json!([])))),
            (Some(orders), Ok((orders_keys, json!(["push"])))),
            (Some(contacts), Err(unknown_usage)),
            (Some(camera), Err(unknown_capability("camera"))),
            (Some(listed_widget), Err(unknown_capability("widget"))),
        ] {
            let bundle = declaration(Path::new("/orders/Cargo.toml"), metadata).map(bundle_keys);
            let expected = expected.map(|(keys, capabilities)| (keys.to_owned(), capabilities));
            assert_eq!(bundle, expected);
        }
    }

    #[test]
    fn entitlements_follow_declared_capabilities() {
        let base = concat!(
            "  <key>application-identifier</key>\n",
            "  <string>com.example.orders</string>\n",
            "  <key>keychain-access-groups</key>\n",
            "  <array>\n",
            "    <string>com.example.orders</string>\n",
            "  </array>\n",
        );
        let push = "  <key>aps-environment</key>\n  <string>development</string>\n";
        for (capabilities, entries) in [
            (vec![], base.to_owned()),
            (vec![Capability::Push], base.to_owned() + push),
        ] {
            let expected = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
                \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
                <plist version=\"1.0\">\n<dict>\n{entries}</dict>\n</plist>\n"
            );
            assert_eq!(entitlements("com.example.orders", &capabilities), expected);
        }
    }

    #[test]
    fn device_info_plist_carries_the_sdk_keys() {
        let sdk = Sdk::read(
            "27.1\n",
            "24A94232\n",
            "Xcode 27.1\nBuild version 27A9275\n",
        )
        .unwrap();
        let app = App {
            name: "Orders".into(),
            bundle_id: "com.example.orders".into(),
            scripts: Vec::new(),
            host_binary: None,
            ios: Declaration::default().ios,
        };
        let device = IosPlatform::Device(Signing {
            identity: "-".into(),
            profile: None,
        });
        for (platform, name, supported) in [
            (IosPlatform::Simulator, "iphonesimulator", "iPhoneSimulator"),
            (device, "iphoneos", "iPhoneOS"),
        ] {
            let expected = [
                format!(
                    "  <key>CFBundleSupportedPlatforms</key>\
                    <array><string>{supported}</string></array>"
                ),
                format!("  <key>DTPlatformName</key><string>{name}</string>"),
                "  <key>DTPlatformVersion</key><string>27.1</string>".into(),
                "  <key>DTPlatformBuild</key><string>24A94232</string>".into(),
                format!("  <key>DTSDKName</key><string>{name}27.1</string>"),
                "  <key>DTSDKBuild</key><string>24A94232</string>".into(),
                "  <key>DTXcode</key><string>2710</string>".into(),
                "  <key>DTXcodeBuild</key><string>27A9275</string>".into(),
            ];
            let plist = info_plist(&app, &platform, &sdk);
            let keys: Vec<_> = plist
                .lines()
                .filter(|line| line.contains("<key>DT") || line.contains("SupportedPlatforms"))
                .collect();
            assert_eq!(keys, expected);
        }
    }

    /// The files under `dir`, relative to it.
    fn files_under(dir: &Path) -> Vec<String> {
        let mut files = Vec::new();
        let mut pending = vec![dir.to_path_buf()];
        while let Some(directory) = pending.pop() {
            for entry in fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    files.push(path.strip_prefix(dir).unwrap().display().to_string());
                }
            }
        }
        files.sort();
        files
    }

    /// The `__TEXT,__entitlements` section of `executable`, which the
    /// simulator reads; empty when there is no executable.
    fn linked_entitlements(executable: &Path, scratch: &Path) -> String {
        if !executable.is_file() {
            return String::new();
        }
        let section = scratch.join("section.plist");
        let extract = Command::new("segedit")
            .arg(executable)
            .args(["-extract", "__TEXT", "__entitlements"])
            .arg(&section)
            .status()
            .unwrap();
        assert!(extract.success());
        fs::read_to_string(section).unwrap()
    }

    #[test]
    fn widget_bundle_layout() {
        let group = concat!(
            "  <key>com.apple.security.application-groups</key>\n",
            "  <array>\n",
            "    <string>group.com.example.orders</string>\n",
            "  </array>\n",
        );
        let appex_keys = [
            "<key>CFBundleIdentifier</key><string>com.example.orders.widget</string>",
            "<key>CFBundleExecutable</key><string>HyperpaneWidget</string>",
            "<key>CFBundleDisplayName</key><string>Open orders</string>",
            "<key>CFBundlePackageType</key><string>XPC!</string>",
            "<key>NSExtensionPointIdentifier</key><string>com.apple.widgetkit-extension</string>",
        ];
        let appex_files = [
            "PlugIns/OrdersWidget.appex/HyperpaneWidget",
            "PlugIns/OrdersWidget.appex/Info.plist",
        ];
        for (widget, files, keys, entitled) in [
            (None, &[][..], &[][..], [false, false]),
            (
                Some("Open orders"),
                &appex_files[..],
                &appex_keys[..],
                [true, true],
            ),
        ] {
            let app = App {
                name: "Orders".into(),
                bundle_id: "com.example.orders".into(),
                scripts: Vec::new(),
                host_binary: None,
                ios: IosDeclaration {
                    widget: widget.map(|name| Widget { name: name.into() }),
                    ..IosDeclaration::default()
                },
            };
            let bundle = tempfile::tempdir().unwrap();
            let scratch = tempfile::tempdir().unwrap();
            widget::build(bundle.path(), &app, &IosPlatform::Simulator, scratch.path()).unwrap();
            assert_eq!(files_under(bundle.path()), files, "{widget:?}");
            let appex = bundle.path().join("PlugIns/OrdersWidget.appex");
            let info = appex.join("Info.plist");
            let info = if info.is_file() {
                fs::read_to_string(info).unwrap()
            } else {
                String::new()
            };
            let present: Vec<_> = appex_keys
                .into_iter()
                .filter(|key| info.lines().any(|line| line.trim() == *key))
                .collect();
            assert_eq!(present, keys, "{widget:?}");
            let app_entitlements = entitlements(&app.bundle_id, &app.ios.declared_capabilities());
            let appex_entitlements =
                linked_entitlements(&appex.join("HyperpaneWidget"), scratch.path());
            let carried = [app_entitlements, appex_entitlements].map(|plist| plist.contains(group));
            assert_eq!(carried, entitled, "{widget:?}");
        }
    }
}
