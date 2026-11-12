use crate::{Capability, Error, ErrorKind, NotificationCategory, RemoteOrigin};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// The file in an iOS app bundle that holds its serialized [`RunConfig`].
pub const BUNDLE_CONFIG: &str = "hyperpane.json";

/// The name an app gets when none is given.
pub const DEFAULT_NAME: &str = "Hyperpane";

/// The host's executable: the macOS binary, and the executable of an iOS app
/// bundle.
pub const HOST_BINARY: &str = "hyperpane-host";

/// Everything one run of the host needs. On macOS it comes from the command
/// line; on iOS, from [`BUNDLE_CONFIG`] next to the executable.
#[derive(Debug, Serialize, Deserialize)]
pub struct RunConfig {
    pub source: Source,
    /// The window title.
    pub name: String,
    /// JavaScript sources injected into every page before the page's own scripts.
    pub scripts: Vec<String>,
    /// What the app declared in `ios.capabilities` and `ios.widget`; nothing
    /// on macOS.
    pub capabilities: Vec<Capability>,
    /// What the app declared in `ios.push.categories`, which the host
    /// registers with iOS; nothing on macOS.
    pub notification_categories: Vec<NotificationCategory>,
    /// What the app declared in `ios.remote-origins`; nothing on macOS.
    pub remote_origins: Vec<RemoteOrigin>,
}

/// Where the pages come from.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    /// A directory published by `fusor build`. In a bundle's configuration, a
    /// relative path resolves against the bundle.
    Publication(PathBuf),
    /// A running development server, such as `fusor dev`.
    Url(String),
}

fn read_script(path: &Path) -> Result<String, Error> {
    fs::read_to_string(path).map_err(|error| {
        Error::new(
            ErrorKind::Configuration,
            format!("cannot read the script {}: {error}", path.display()),
            "pass a readable JavaScript file to --script",
        )
    })
}

impl RunConfig {
    /// Reads the `scripts` to inject from their files.
    pub fn new(
        source: Source,
        name: String,
        scripts: &[PathBuf],
        capabilities: Vec<Capability>,
        notification_categories: Vec<NotificationCategory>,
    ) -> Result<Self, Error> {
        Ok(Self {
            source,
            name,
            scripts: scripts
                .iter()
                .map(|path| read_script(path))
                .collect::<Result<_, _>>()?,
            capabilities,
            notification_categories,
            remote_origins: Vec::new(),
        })
    }

    /// The configuration in [`BUNDLE_CONFIG`] beside this executable, as an
    /// iOS app bundle holds it.
    pub fn in_bundle() -> Result<Self, Error> {
        let invalid_bundle = |message: String| {
            Error::new(
                ErrorKind::Configuration,
                message,
                "rebuild the app with `hyperpane bundle --ios` or `hyperpane run --ios`",
            )
        };
        let executable = std::env::current_exe()
            .map_err(|error| invalid_bundle(format!("cannot locate the app bundle: {error}")))?;
        let bundle = executable
            .parent()
            .ok_or_else(|| invalid_bundle("the executable is not inside an app bundle".into()))?;
        let path = bundle.join(BUNDLE_CONFIG);
        let bytes = fs::read(&path)
            .map_err(|error| invalid_bundle(format!("cannot read {}: {error}", path.display())))?;
        let mut config: Self = serde_json::from_slice(&bytes)
            .map_err(|error| invalid_bundle(format!("{} is invalid: {error}", path.display())))?;
        if let Source::Publication(publication) = &mut config.source {
            *publication = bundle.join(&*publication);
        }
        Ok(config)
    }
}
