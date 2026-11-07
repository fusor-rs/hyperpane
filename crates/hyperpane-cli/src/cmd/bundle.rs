mod link;

use super::{App, AppOptions};
use crate::{
    host::{self, HOST_BINARY, IOS_SIMULATOR_TARGET, MINIMUM_IOS},
    project::{IosDeclaration, Project},
    report, tool,
};
use clap::Args;
use hyperpane_shell::{
    BUNDLE_CONFIG, Capability, Error, ErrorKind, Publication, RunConfig, Source, read_script,
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

/// Where the host finds the publication, relative to the bundle.
const BUNDLE_PUBLICATION: &str = "publication";
const PACKAGE_TYPE: &str = "APPL????";
const APP_VERSION: &str = "1.0";
const BUILD_NUMBER: &str = "1";
const PLIST_INDENT: &str = "  ";
/// The APNs environment an app without a provisioning profile registers with.
const APS_ENVIRONMENT: &str = "development";

#[derive(Args)]
pub(crate) struct Bundle {
    #[command(flatten)]
    project: Project,
    /// Bundle for the iOS Simulator
    #[arg(long, required = true)]
    ios: bool,
    /// The directory that receives <name>.app
    #[arg(long)]
    out: PathBuf,
    #[command(flatten)]
    app: AppOptions,
}

impl Bundle {
    pub(super) fn run(self) -> Result<(), Error> {
        report::banner("iOS Simulator bundle");
        let (dist, declaration) = self.project.built()?;
        let bundle = ios(&dist, &self.app.declared(declaration), &self.out)?;
        report::field("Bundle", &bundle.display().to_string());
        Ok(())
    }
}

/// Assembles `<name>.app` in `out` from `dist`, the directory `fusor build`
/// wrote, replacing an app that hyperpane assembled there before, and links the
/// host for the iOS Simulator into it.
pub(super) fn ios(dist: &Path, app: &App, out: &Path) -> Result<PathBuf, Error> {
    Publication::open(dist)?;
    validate(app)?;
    validate_out(dist, out)?;
    let config = run_config(app)?;
    let library = host::library(app.host_binary.as_deref(), IOS_SIMULATOR_TARGET)?;
    let info = info_plist(app, &simulator_sdk_version()?);
    let bundle = out.join(format!("{}.app", app.name));
    let assembling = report::step(&format!("Assembling {}.app", app.name));
    remove_previous(&bundle)?;
    write_bundle(&bundle, &info, &config, dist).map_err(|error| {
        Error::new(
            ErrorKind::Bundle,
            format!("cannot write {}: {error}", bundle.display()),
            "check that the output directory is writable and has free space",
        )
    })?;
    assembling.done(&format!("Assembled {}.app", app.name));
    let linking = report::step(&format!("Linking {HOST_BINARY} for {IOS_SIMULATOR_TARGET}"));
    let entitlements = entitlements(&app.bundle_id, &app.ios.capabilities);
    link::link(&library, &entitlements, &bundle.join(HOST_BINARY))?;
    linking.done(&format!("Linked {HOST_BINARY}"));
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
        capabilities: app.ios.capabilities.clone(),
    })
}

fn write_bundle(bundle: &Path, info: &str, config: &RunConfig, dist: &Path) -> io::Result<()> {
    fs::create_dir_all(bundle)?;
    fs::write(bundle.join("Info.plist"), info)?;
    fs::write(bundle.join("PkgInfo"), PACKAGE_TYPE)?;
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
/// without end.
fn validate_out(dist: &Path, out: &Path) -> Result<(), Error> {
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
    if !resolve(out)?.starts_with(resolve(dist)?) {
        return Ok(());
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

fn remove_previous(bundle: &Path) -> Result<(), Error> {
    if !bundle.exists() {
        return Ok(());
    }
    if !bundle.join(BUNDLE_CONFIG).is_file() {
        return Err(Error::new(
            ErrorKind::Bundle,
            format!(
                "{} exists and was not assembled by hyperpane",
                bundle.display()
            ),
            "choose another --out directory or --name",
        ));
    }
    fs::remove_dir_all(bundle).map_err(|error| {
        Error::new(
            ErrorKind::Bundle,
            format!("cannot replace {}: {error}", bundle.display()),
            "remove it and try again",
        )
    })
}

fn simulator_sdk_version() -> Result<String, Error> {
    let version = tool::capture(
        Command::new("xcrun").args(["--sdk", "iphonesimulator", "--show-sdk-version"]),
        ErrorKind::Toolchain,
        "install Xcode with the iOS platform; `hyperpane doctor` checks the setup",
    )?;
    Ok(version.trim().to_owned())
}

/// `UILaunchScreen` must be present, even empty, or iOS shows the app in a
/// 320 by 480 point compatibility window.
const INFO_PLIST: &str = include_str!("bundle/Info.plist");

fn info_plist(app: &App, sdk_version: &str) -> String {
    let name = escape_xml(&app.name);
    let declared = plist_entries(&declared_keys(&app.ios), 1);
    let values = [
        ("{{bundle_id}}", app.bundle_id.as_str()),
        ("{{executable}}", HOST_BINARY),
        ("{{name}}", &name),
        ("{{app_version}}", APP_VERSION),
        ("{{build_number}}", BUILD_NUMBER),
        ("{{minimum_ios}}", MINIMUM_IOS),
        ("{{sdk_version}}", sdk_version),
        ("{{declared}}", &declared),
    ];
    values
        .iter()
        .fold(INFO_PLIST.to_owned(), |plist, (placeholder, value)| {
            plist.replace(placeholder, value)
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
    }));
    ENTITLEMENTS_PLIST.replace("{{entitlements}}", &plist_entries(&entries, 1))
}

/// A value in the part of a plist that hyperpane generates.
enum PlistValue {
    String(String),
    Array(Vec<PlistValue>),
    Dict(Vec<(&'static str, PlistValue)>),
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
    use super::{App, declared_keys, entitlements, plist_entries, run_config};
    use crate::project::{Declaration, declaration};
    use hyperpane_shell::{Capability, Error, ErrorKind};
    use serde_json::{Value, json};
    use std::path::Path;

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
        let unknown_capability = Error::new(
            ErrorKind::Configuration,
            "[package.metadata.hyperpane] in /orders/Cargo.toml declares the unknown \
                capability \"camera\"",
            "declare only these in ios.capabilities: push",
        );
        let camera = json!({ "ios": { "capabilities": ["camera"] } });
        for (metadata, expected) in [
            (None, Ok(("", json!([])))),
            (Some(orders), Ok((orders_keys, json!(["push"])))),
            (Some(contacts), Err(unknown_usage)),
            (Some(camera), Err(unknown_capability)),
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
}
