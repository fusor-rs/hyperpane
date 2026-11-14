mod assets;
mod extension;
mod notification_service;
mod widget;

pub(crate) use assets::LAUNCH_BACKGROUND;

use crate::{
    HostLibrary, IosDeclaration, Platform, Signing,
    entitlements::entitlements,
    info_plist::{INFO_PLIST_FILE, info_plist},
    link,
    sdk::Sdk,
    sign,
};
use hyperpane_core::{
    BUNDLE_CONFIG, Error, ErrorKind, HOST_BINARY, Publication, RunConfig, Source,
};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use tempfile::TempDir;

/// Where the host finds the publication, relative to the bundle.
const BUNDLE_PUBLICATION: &str = "publication";
const PACKAGE_TYPE: &str = "APPL????";
const PRIVACY_MANIFEST_FILE: &str = "PrivacyInfo.xcprivacy";
/// The reasons for the APIs Rust's standard library calls that Apple requires
/// a reason for: file timestamps and the system boot time.
const PRIVACY_MANIFEST: &str = include_str!("PrivacyInfo.xcprivacy");
const ENTITLEMENTS_FILE: &str = "entitlements.plist";
pub(crate) const OUT_REMEDY: &str =
    "check that the output directory is writable and has free space";
pub(crate) const OCCUPIED_REMEDY: &str = "choose another --out directory or --name";
pub(crate) const SCRATCH_REMEDY: &str = "check that the system's temporary directory is writable";

/// The app `run` and `bundle` build: the options given, then what the
/// application declares, then the defaults.
pub struct App {
    pub name: String,
    pub bundle_id: String,
    pub scripts: Vec<PathBuf>,
    pub ios: IosDeclaration,
}

/// `<name>.app` for one platform, built by [`Bundle::assemble`], then
/// [`Bundle::link`], then for a device [`Bundle::sign`].
pub struct Bundle<'a> {
    app: &'a App,
    platform: &'a Platform,
    source: &'a Source,
    path: PathBuf,
    info: String,
    config: RunConfig,
    /// Written by `new` into `scratch`, which lives as long as the bundle.
    entitlements: PathBuf,
    scratch: TempDir,
}

impl<'a> Bundle<'a> {
    /// Checks the pages' `source`: a directory `fusor build` wrote, which the
    /// bundle copies, or the address of `fusor dev`, which a development
    /// bundle loads. Also checks the app and the output directory `out`, and
    /// reads the scripts and the SDK.
    pub fn new(
        source: &'a Source,
        app: &'a App,
        platform: &'a Platform,
        out: &Path,
    ) -> Result<Self, Error> {
        if let Source::Publication(dist) = source {
            Publication::open(dist)?;
        }
        validate(app)?;
        let out = validate_out(source, out)?;
        let config = run_config(source, app)?;
        let info = info_plist(app, platform, &Sdk::installed(platform)?);
        let scratch = scratch()?;
        let entitlements = write_scratch(
            scratch.path(),
            ENTITLEMENTS_FILE,
            &entitlements(&app.bundle_id, &app.ios.declared_capabilities()),
        )?;
        Ok(Self {
            app,
            platform,
            source,
            path: out.join(format!("{}.app", app.name)),
            info,
            config,
            entitlements,
            scratch,
        })
    }

    /// The bundle's absolute path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Writes the bundle, its asset catalog and its extensions, replacing
    /// only a bundle hyperpane assembled.
    pub fn assemble(&self) -> Result<(), Error> {
        let bundle = &self.path;
        remove_previous(bundle, || Ok(bundle.join(BUNDLE_CONFIG).is_file()))?;
        write_bundle(bundle, &self.info, &self.config, self.source)
            .map_err(|error| cannot_write(bundle, &error, OUT_REMEDY))?;
        self.compile_assets()?;
        self.build_widget()?;
        self.build_notification_service()
    }

    /// Links the host `library` into the bundle with the app's entitlements.
    pub fn link(&self, library: &HostLibrary) -> Result<(), Error> {
        let mut swiftc = link::swiftc(self.platform);
        swiftc.arg(&library.archive).args(&library.link_flags);
        self.link_reload(&mut swiftc)?;
        link::link(
            &mut swiftc,
            self.platform,
            &self.entitlements,
            &self.path.join(HOST_BINARY),
        )
    }

    /// Signs the linked bundle with the entitlements it was linked with.
    pub fn sign(&self, signing: &Signing) -> Result<(), Error> {
        sign::sign(&self.path, signing, &self.entitlements)
    }
}

/// What the bundle's `hyperpane.json` holds.
pub(crate) fn run_config(source: &Source, app: &App) -> Result<RunConfig, Error> {
    let bundled = match source {
        Source::Publication(_) => Source::Publication(BUNDLE_PUBLICATION.into()),
        Source::Url(url) => Source::Url(url.clone()),
    };
    let mut config = RunConfig::new(
        bundled,
        app.name.clone(),
        &app.scripts,
        app.ios.declared_capabilities(),
        app.ios.notification_categories(),
    )?;
    config.remote_origins = app.ios.remote_origins.clone();
    Ok(config)
}

fn write_bundle(bundle: &Path, info: &str, config: &RunConfig, source: &Source) -> io::Result<()> {
    fs::create_dir_all(bundle)?;
    fs::write(bundle.join(INFO_PLIST_FILE), info)?;
    fs::write(bundle.join("PkgInfo"), PACKAGE_TYPE)?;
    fs::write(bundle.join(PRIVACY_MANIFEST_FILE), PRIVACY_MANIFEST)?;
    fs::write(
        bundle.join(BUNDLE_CONFIG),
        serde_json::to_vec_pretty(config)?,
    )?;
    match source {
        Source::Publication(dist) => copy_directory(dist, &bundle.join(BUNDLE_PUBLICATION)),
        Source::Url(_) => Ok(()),
    }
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

/// The bundle copies a publication, so a bundle written inside it would copy
/// itself without end. Returns `out` as an absolute path.
fn validate_out(source: &Source, out: &Path) -> Result<PathBuf, Error> {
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
    let Source::Publication(dist) = source else {
        return Ok(resolved);
    };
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
pub(crate) fn remove_previous(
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

pub(crate) fn scratch() -> Result<TempDir, Error> {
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
    fs::write(&path, contents).map_err(|error| cannot_write(&path, &error, SCRATCH_REMEDY))?;
    Ok(path)
}

fn cannot_write(path: &Path, error: &io::Error, remedy: &str) -> Error {
    Error::new(
        ErrorKind::Bundle,
        format!("cannot write {}: {error}", path.display()),
        remedy,
    )
}

pub(crate) fn copy_directory(from: &Path, to: &Path) -> io::Result<()> {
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
