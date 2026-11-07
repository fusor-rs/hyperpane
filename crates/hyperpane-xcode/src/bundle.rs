use crate::{
    HostLibrary, IosDeclaration, Platform, Signing, assets,
    entitlements::entitlements,
    info_plist::{INFO_PLIST_FILE, info_plist},
    link,
    sdk::Sdk,
    sign, widget,
};
use hyperpane_core::{
    BUNDLE_CONFIG, Error, ErrorKind, HOST_BINARY, Publication, RunConfig, Source, read_script,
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
    dist: &'a Path,
    path: PathBuf,
    info: String,
    config: RunConfig,
    /// Lives as long as the bundle: `sign` reads the entitlements `link`
    /// writes here.
    scratch: TempDir,
}

impl<'a> Bundle<'a> {
    /// Checks the publication in `dist`, the directory `fusor build` wrote,
    /// the app and the output directory `out`, and reads the scripts and the
    /// SDK.
    pub fn new(
        dist: &'a Path,
        app: &'a App,
        platform: &'a Platform,
        out: &Path,
    ) -> Result<Self, Error> {
        Publication::open(dist)?;
        validate(app)?;
        let out = validate_out(dist, out)?;
        let config = run_config(app)?;
        let info = info_plist(app, platform, &Sdk::installed(platform)?);
        Ok(Self {
            app,
            platform,
            dist,
            path: out.join(format!("{}.app", app.name)),
            info,
            config,
            scratch: scratch()?,
        })
    }

    /// The bundle's absolute path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Writes the bundle, its asset catalog and its widget extension,
    /// replacing only a bundle hyperpane assembled.
    pub fn assemble(&self) -> Result<(), Error> {
        let bundle = &self.path;
        remove_previous(bundle, || Ok(bundle.join(BUNDLE_CONFIG).is_file()))?;
        write_bundle(bundle, &self.info, &self.config, self.dist)
            .map_err(|error| cannot_write(bundle, &error, OUT_REMEDY))?;
        assets::compile(bundle, &self.app.ios, self.platform.sdk())?;
        widget::build(bundle, self.app, self.platform, self.scratch.path())
    }

    /// Links the host `library` into the bundle with the app's entitlements.
    pub fn link(&self, library: &HostLibrary) -> Result<(), Error> {
        let entitlements = write_scratch(
            self.scratch.path(),
            ENTITLEMENTS_FILE,
            &entitlements(&self.app.bundle_id, &self.app.ios.declared_capabilities()),
        )?;
        let mut swiftc = link::swiftc(self.platform);
        swiftc.arg(&library.archive).args(&library.link_flags);
        widget::link_reload(&mut swiftc, self.app, self.scratch.path())?;
        link::link(
            &mut swiftc,
            self.platform,
            &entitlements,
            &self.path.join(HOST_BINARY),
        )
    }

    /// Signs the linked bundle with the entitlements it was linked with.
    pub fn sign(&self, signing: &Signing) -> Result<(), Error> {
        let entitlements = self.scratch.path().join(ENTITLEMENTS_FILE);
        sign::sign(&self.path, signing, &entitlements)
    }
}

/// What the bundle's `hyperpane.json` holds.
pub(crate) fn run_config(app: &App) -> Result<RunConfig, Error> {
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
pub(crate) fn write_scratch(
    directory: &Path,
    file: &str,
    contents: &str,
) -> Result<PathBuf, Error> {
    let path = directory.join(file);
    fs::write(&path, contents).map_err(|error| cannot_write(&path, &error, SCRATCH_REMEDY))?;
    Ok(path)
}

pub(crate) fn cannot_write(path: &Path, error: &io::Error, remedy: &str) -> Error {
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
