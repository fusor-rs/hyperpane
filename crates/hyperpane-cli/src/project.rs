use crate::report;
use clap::Args;
use hyperpane_core::{Capability, Error, ErrorKind};
use hyperpane_utils::tool;
use hyperpane_xcode::IosDeclaration;
use serde::Deserialize;
use serde_json::Value;
use std::{
    ffi::OsString,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

/// Names the fusor CLI to build with; `just consumer` points it at the
/// sibling fusor checkout.
const FUSOR_BIN: &str = "FUSOR_BIN";
/// fusor's default for `[package.metadata.fusor] output`; fusor reports no
/// output directory itself: https://github.com/fusor-rs/fusor/issues/68
const DEFAULT_OUTPUT: &str = "dist";
const PROJECT_REMEDY: &str =
    "run hyperpane in a fusor application, or pass --manifest-path or --dist";
const DEV_REMEDY: &str = "fix the errors above; `hyperpane doctor` checks the fusor CLI";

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

    /// `fusor dev` serving the application, started now, and what the
    /// application declares.
    pub(crate) fn served(&self) -> Result<(DevServer, Declaration), Error> {
        let manifest = self.manifest()?;
        let (name, _, declaration) = application(&manifest)?;
        let starting = report::step(&format!("Starting fusor dev for {name}"));
        let server = DevServer::start(&manifest)?;
        starting.done(&format!("Serving {name} at {}", server.url));
        Ok((server, declaration))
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

/// A running `fusor dev`, which rebuilds the application on every change and
/// refreshes the pages it serves.
pub(crate) struct DevServer {
    process: Child,
    pub(crate) url: String,
}

impl DevServer {
    /// Waits until the first build is served: `fusor dev` writes its address
    /// to standard output then, when that is not a terminal.
    fn start(manifest: &Path) -> Result<Self, Error> {
        let mut process = fusor()
            .args(["dev", "--manifest-path"])
            .arg(manifest)
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|error| dev_error(&format!("cannot start fusor dev: {error}")))?;
        let output = process
            .stdout
            .take()
            .expect("fusor dev's standard output is piped");
        let mut url = String::new();
        BufReader::new(output)
            .read_line(&mut url)
            .map_err(|error| dev_error(&format!("cannot read fusor dev's address: {error}")))?;
        if url.is_empty() {
            return Err(exited(&mut process));
        }
        Ok(Self {
            process,
            url: url.trim_end().to_owned(),
        })
    }

    /// Waits until `fusor dev` ends on its own: Ctrl+C ends this process
    /// with it.
    pub(crate) fn wait_for_exit(mut self) -> Error {
        exited(&mut self.process)
    }

    pub(crate) fn stop(mut self) -> Result<(), Error> {
        self.process
            .kill()
            .and_then(|()| self.process.wait())
            .map_err(|error| dev_error(&format!("cannot stop fusor dev: {error}")))?;
        Ok(())
    }
}

fn exited(process: &mut Child) -> Error {
    match process.wait() {
        Ok(status) => dev_error(&format!("fusor dev exited with {status}")),
        Err(error) => dev_error(&format!("cannot wait for fusor dev: {error}")),
    }
}

fn dev_error(message: &str) -> Error {
    Error::new(ErrorKind::Toolchain, message, DEV_REMEDY)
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
    let declaration: Declaration = serde_json::from_value(hyperpane).map_err(|error| {
        Error::new(
            ErrorKind::Configuration,
            format!(
                "[package.metadata.hyperpane] in {} is invalid: {error}",
                manifest.display()
            ),
            "correct it as docs/ios.md describes under \"Declaring the app\"",
        )
    })?;
    declaration.ios.validate()?;
    Ok(declaration)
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
        .filter(listed)
        .map(Capability::name)
        .collect();
    Err(Error::new(
        ErrorKind::Configuration,
        format!(
            "[package.metadata.hyperpane] in {} declares the unknown capability {unknown:?}",
            manifest.display()
        ),
        format!(
            "list capabilities in [package.metadata.hyperpane.ios] from: {}; declare the widget \
                with {}",
            known.join(", "),
            Capability::Widget.declaration()
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::declaration;
    use hyperpane_core::{Error, ErrorKind};
    use serde_json::json;
    use std::path::Path;

    fn unknown_capability(name: &str) -> Error {
        Error::new(
            ErrorKind::Configuration,
            format!(
                "[package.metadata.hyperpane] in /orders/Cargo.toml declares the unknown \
                    capability \"{name}\""
            ),
            "list capabilities in [package.metadata.hyperpane.ios] from: push, clipboard, \
                haptics, keychain, device, settings, location, biometrics, share, photos, \
                files, web-auth, proxy, signing-key, trust; declare the widget with \
                widget = { name = \"…\" }",
        )
    }

    #[test]
    fn hyperpane_metadata_maps_to_a_declaration() {
        let orders = json!({
            "name": "Orders",
            "bundle-id": "com.example.orders",
            "ios": {
                "capabilities": ["push"],
                "url-schemes": ["orders"],
                "usage": { "location": "Shows the stores near you.", "camera": "Scans receipts." },
            },
        });
        let unknown_usage = Error::new(
            ErrorKind::Configuration,
            "[package.metadata.hyperpane] in /orders/Cargo.toml is invalid: \
                unknown variant `contacts`, expected one of \
                `camera`, `microphone`, `location`, `face-id`, `photo-library-add`, \
                `local-network`",
            "correct it as docs/ios.md describes under \"Declaring the app\"",
        );
        let contacts = json!({ "ios": { "usage": { "contacts": "Finds your friends." } } });
        let camera = json!({ "ios": { "capabilities": ["camera"] } });
        let listed_widget = json!({ "ios": { "capabilities": ["widget"] } });
        let push = json!({
            "background": true,
            "service-extension": true,
            "categories": [{
                "id": "message",
                "actions": [{ "id": "reply", "title": "Reply", "input": { "button": "Send" } }],
            }],
        });
        let configured = json!({ "ios": { "capabilities": ["push"], "push": push } });
        let undeclared = json!({ "ios": { "push": { "background": true } } });

        let undeclared_push = Error::new(
            ErrorKind::Configuration,
            "[package.metadata.hyperpane.ios.push] configures push, which the app does not declare",
            "declare capabilities = [\"push\"] in [package.metadata.hyperpane.ios]",
        );
        for (metadata, expected) in [
            (None, Ok(json!([]))),
            (Some(orders), Ok(json!(["push"]))),
            (Some(contacts), Err(unknown_usage)),
            (Some(camera), Err(unknown_capability("camera"))),
            (Some(listed_widget), Err(unknown_capability("widget"))),
            (Some(configured), Ok(json!(["push"]))),
            (Some(undeclared), Err(undeclared_push)),
        ] {
            let capabilities = declaration(Path::new("/orders/Cargo.toml"), metadata)
                .map(|declared| serde_json::to_value(declared.ios.capabilities).unwrap());
            assert_eq!(capabilities, expected);
        }
    }
}
