use crate::{report, tool};
use clap::Args;
use hyperpane_shell::{Capability, Error, ErrorKind};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// Names the fusor CLI to build with; `just consumer` points it at the
/// sibling fusor checkout.
const FUSOR_BIN: &str = "FUSOR_BIN";
/// fusor's default for `[package.metadata.fusor] output`; fusor reports no
/// output directory itself: https://github.com/fusor-rs/fusor/issues/68
const DEFAULT_OUTPUT: &str = "dist";
const PROJECT_REMEDY: &str =
    "run hyperpane in a fusor application, or pass --manifest-path or --dist";

/// The fusor application to show: built now, or already built.
#[derive(Args)]
pub(crate) struct Project {
    /// Cargo.toml of the fusor application [default: the one Cargo finds from
    /// this directory]
    #[arg(long)]
    manifest_path: Option<PathBuf>,
    /// Skip the build and use this directory that `fusor build` wrote
    #[arg(long, conflicts_with = "manifest_path")]
    dist: Option<PathBuf>,
}

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    manifest_path: PathBuf,
    metadata: Option<PackageMetadata>,
}

#[derive(Deserialize)]
struct PackageMetadata {
    fusor: Option<FusorMetadata>,
    hyperpane: Option<Value>,
}

#[derive(Deserialize)]
struct FusorMetadata {
    output: Option<PathBuf>,
}

/// What an application declares in `[package.metadata.hyperpane]`; nothing
/// for `--dist`, which has no manifest.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "kebab-case", deny_unknown_fields)]
pub(crate) struct Declaration {
    pub(crate) name: Option<String>,
    pub(crate) bundle_id: Option<String>,
    pub(crate) ios: IosDeclaration,
}

/// `[package.metadata.hyperpane.ios]`
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "kebab-case", deny_unknown_fields)]
pub(crate) struct IosDeclaration {
    pub(crate) capabilities: Vec<Capability>,
    pub(crate) url_schemes: Vec<String>,
    pub(crate) usage: BTreeMap<Usage, String>,
    /// A 1024 by 1024 pixel PNG; relative to the application's directory in
    /// `Cargo.toml`, and resolved against it when read.
    pub(crate) icon: Option<PathBuf>,
    pub(crate) launch_background: Option<Color>,
    /// A WidgetKit widget, which also declares the widget capability.
    pub(crate) widget: Option<Widget>,
}

impl IosDeclaration {
    /// `capabilities`, and the widget capability when `widget` declares one.
    pub(crate) fn declared_capabilities(&self) -> Vec<Capability> {
        let widget = self.widget.as_ref().map(|_| Capability::Widget);
        self.capabilities.iter().copied().chain(widget).collect()
    }
}

/// `[package.metadata.hyperpane.ios] widget`
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Widget {
    /// What the widget gallery calls the widget.
    pub(crate) name: String,
}

/// A color written `#RRGGBB`.
#[derive(Deserialize)]
#[serde(try_from = "String")]
pub(crate) struct Color {
    pub(crate) red: u8,
    pub(crate) green: u8,
    pub(crate) blue: u8,
}

impl TryFrom<String> for Color {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let digits = text.strip_prefix('#').filter(|digits| {
            digits.len() == 6 && digits.chars().all(|digit| digit.is_ascii_hexdigit())
        });
        let Some(digits) = digits else {
            return Err(format!("{text:?} is not a color written #RRGGBB"));
        };
        let value = u32::from_str_radix(digits, 16).expect("six hexadecimal digits fit in a u32");
        let [_, red, green, blue] = value.to_be_bytes();
        Ok(Self { red, green, blue })
    }
}

/// A key of `[package.metadata.hyperpane.ios.usage]`: why the app uses a
/// protected resource, which iOS shows when it asks the person.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Usage {
    Camera,
    Microphone,
    Location,
    FaceId,
    PhotoLibraryAdd,
}

impl Usage {
    /// The Info.plist key that carries the description.
    pub(crate) fn info_key(self) -> &'static str {
        match self {
            Self::Camera => "NSCameraUsageDescription",
            Self::Microphone => "NSMicrophoneUsageDescription",
            Self::Location => "NSLocationWhenInUseUsageDescription",
            Self::FaceId => "NSFaceIDUsageDescription",
            Self::PhotoLibraryAdd => "NSPhotoLibraryAddUsageDescription",
        }
    }
}

/// The fusor CLI named by `FUSOR_BIN`, otherwise `fusor` on the `PATH`.
pub(crate) fn fusor() -> Command {
    Command::new(std::env::var_os(FUSOR_BIN).unwrap_or_else(|| OsString::from("fusor")))
}

impl Project {
    /// `--dist`, or the output of `fusor build` run on the application now,
    /// and what the application declares.
    pub(crate) fn built(&self) -> Result<(PathBuf, Declaration), Error> {
        if let Some(dist) = &self.dist {
            return Ok((dist.clone(), Declaration::default()));
        }
        let manifest = self.manifest()?;
        let (name, output, declaration) = application(&manifest)?;
        let building = report::step(&format!("Building {name} with fusor"));
        tool::capture(
            fusor()
                .args(["build", "--quiet", "--manifest-path"])
                .arg(&manifest)
                .stderr(Stdio::inherit()),
            ErrorKind::Toolchain,
            "fix the build errors above; `hyperpane doctor` checks the fusor CLI",
        )?;
        building.done(&format!("Built {name}"));
        Ok((output, declaration))
    }

    fn manifest(&self) -> Result<PathBuf, Error> {
        let mut locate = Command::new("cargo");
        locate.args(["locate-project", "--message-format", "plain"]);
        if let Some(manifest_path) = &self.manifest_path {
            locate.arg("--manifest-path").arg(manifest_path);
        }
        let manifest = tool::capture(&mut locate, ErrorKind::Configuration, PROJECT_REMEDY)?;
        Ok(PathBuf::from(manifest.trim()))
    }
}

/// The name of the package of `manifest`, where `fusor build` writes it, and
/// what it declares.
fn application(manifest: &Path) -> Result<(String, PathBuf, Declaration), Error> {
    let listing = tool::capture(
        Command::new("cargo")
            .args(["metadata", "--format-version", "1", "--no-deps"])
            .arg("--manifest-path")
            .arg(manifest),
        ErrorKind::Configuration,
        PROJECT_REMEDY,
    )?;
    let metadata: Metadata = serde_json::from_str(&listing).map_err(|error| {
        Error::new(
            ErrorKind::Configuration,
            format!("cannot read Cargo's metadata: {error}"),
            PROJECT_REMEDY,
        )
    })?;
    let (name, fusor, hyperpane) = metadata
        .packages
        .into_iter()
        .find(|package| package.manifest_path == manifest)
        .and_then(|package| {
            let metadata = package.metadata?;
            Some((package.name, metadata.fusor?, metadata.hyperpane))
        })
        .ok_or_else(|| {
            Error::new(
                ErrorKind::Configuration,
                format!("{} is not a fusor application", manifest.display()),
                "pass the Cargo.toml that has [package.metadata.fusor] with --manifest-path",
            )
        })?;
    let root = manifest
        .parent()
        .expect("a manifest Cargo located is a file in its package directory");
    let output = root.join(fusor.output.unwrap_or_else(|| DEFAULT_OUTPUT.into()));
    let mut declaration = declaration(manifest, hyperpane)?;
    declaration.ios.icon = declaration.ios.icon.map(|icon| root.join(icon));
    Ok((name, output, declaration))
}

pub(crate) fn declaration(manifest: &Path, hyperpane: Option<Value>) -> Result<Declaration, Error> {
    let Some(hyperpane) = hyperpane else {
        return Ok(Declaration::default());
    };
    known_capabilities(manifest, &hyperpane)?;
    serde_json::from_value(hyperpane).map_err(|error| {
        Error::new(
            ErrorKind::Configuration,
            format!(
                "[package.metadata.hyperpane] in {} is invalid: {error}",
                manifest.display()
            ),
            "correct it as docs/ios.md describes under \"Declaring the app\"",
        )
    })
}

/// Checked before the rest, so that the remedy, not only the message, lists
/// the capabilities there are. The widget is declared by `ios.widget` alone.
fn known_capabilities(manifest: &Path, hyperpane: &Value) -> Result<(), Error> {
    let listed = |capability: &Capability| *capability != Capability::Widget;
    let declared = hyperpane
        .pointer("/ios/capabilities")
        .and_then(Value::as_array);
    let unknown = declared
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .find(|name| Capability::named(name).filter(listed).is_none());
    let Some(unknown) = unknown else {
        return Ok(());
    };
    let known: Vec<_> = Capability::ALL
        .into_iter()
        .map(Capability::declaration)
        .collect();
    Err(Error::new(
        ErrorKind::Configuration,
        format!(
            "[package.metadata.hyperpane] in {} declares the unknown capability {unknown:?}",
            manifest.display()
        ),
        format!(
            "declare each capability in [package.metadata.hyperpane.ios] as one of: {}",
            known.join(", ")
        ),
    ))
}
