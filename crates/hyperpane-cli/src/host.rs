use crate::{report, tool};
use hyperpane_core::{Error, ErrorKind};
use serde::Deserialize;
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub(crate) const HOST_BINARY: &str = "hyperpane-host";
const HOST_PACKAGE: &str = "hyperpane-apple";
/// The iOS host as a release ships it, and as a CLI from crates.io builds it.
const HOST_LIBRARY: &str = "libhyperpane_host.a";
/// A host library's link flags are in the file beside it with this extension.
const LINK_FLAGS_EXTENSION: &str = "link";
/// The package a CLI installed from crates.io generates to build the host
/// library; its library is [`HOST_LIBRARY`].
const WRAPPER_PACKAGE: &str = "hyperpane-host";
const WRAPPER_SOURCE: &str = "use hyperpane_apple as _;\n";
/// The line on which rustc prints what a static library must be linked with.
const NATIVE_LIBRARIES: &str = "note: native-static-libs:";
pub(crate) const IOS_SIMULATOR_TARGET: &str = "aarch64-apple-ios-sim";
pub(crate) const IOS_DEVICE_TARGET: &str = "aarch64-apple-ios";
pub(crate) const MAC_TARGET: &str = if cfg!(target_arch = "aarch64") {
    "aarch64-apple-darwin"
} else {
    "x86_64-apple-darwin"
};
/// The oldest iOS a bundle declares; the host is compiled for the same release.
/// fusor states no oldest WebKit: https://github.com/fusor-rs/fusor/issues/66
pub(crate) const MINIMUM_IOS: &str = "17.0";
/// A release archive, and `install.sh`, put `hosts/<target>/` beside `bin/`.
const SHIPPED_HOSTS: &str = "../hosts";
/// Where a CLI installed from crates.io keeps the hosts it installs, in the
/// home directory.
const INSTALLED_HOSTS: &str = ".hyperpane/cache";
/// The checkout this CLI was built from, when it was built from one.
const WORKSPACE_MANIFEST: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml");
/// Every crate shares the workspace version, so it is also [`HOST_PACKAGE`]'s.
const VERSION: &str = env!("CARGO_PKG_VERSION");
const HOST_REMEDY: &str = "fix the errors above, or pass a prebuilt host with --host-binary";

#[derive(Deserialize)]
#[serde(tag = "reason", rename_all = "kebab-case")]
enum CargoMessage {
    CompilerArtifact {
        filenames: Vec<PathBuf>,
    },
    #[serde(other)]
    Other,
}

/// The iOS host: a static library that exports `main`, which the CLI links
/// into each app, and the frameworks and system libraries it needs.
pub(crate) struct HostLibrary {
    pub(crate) archive: PathBuf,
    pub(crate) link_flags: Vec<String>,
}

impl HostLibrary {
    /// The library at `archive`, with the link flags saved beside it.
    fn read(archive: &Path) -> Result<Self, Error> {
        let path = archive.with_extension(LINK_FLAGS_EXTENSION);
        let flags = fs::read_to_string(&path).map_err(|error| {
            Error::new(
                ErrorKind::Configuration,
                format!(
                    "cannot read the host's link flags from {}: {error}",
                    path.display()
                ),
                "keep the .link file that came with the host library beside it",
            )
        })?;
        Ok(Self {
            archive: archive.to_path_buf(),
            link_flags: flags.split_whitespace().map(str::to_owned).collect(),
        })
    }

    fn write_link_flags(&self) -> Result<(), Error> {
        let path = self.archive.with_extension(LINK_FLAGS_EXTENSION);
        fs::write(&path, self.link_flags.join(" ")).map_err(|error| cannot_write(&path, &error))
    }
}

/// The host executable for `target`: the one given, the one shipped with this
/// CLI, one built from the checkout this CLI was built from, or one installed
/// from crates.io at this CLI's version.
pub(crate) fn executable(given: Option<&Path>, target: &str) -> Result<PathBuf, Error> {
    if let Some(given) = given {
        return Ok(given.to_path_buf());
    }
    let shipped = shipped(target)?.join(HOST_BINARY);
    if shipped.is_file() {
        return Ok(shipped);
    }
    if Path::new(WORKSPACE_MANIFEST).is_file() {
        return build_executable(target);
    }
    install_executable(target)
}

/// The host library for `target`, found the way [`executable`] finds the
/// executable.
pub(crate) fn library(given: Option<&Path>, target: &str) -> Result<HostLibrary, Error> {
    if let Some(given) = given {
        return HostLibrary::read(given);
    }
    let shipped = shipped(target)?.join(HOST_LIBRARY);
    if shipped.is_file() {
        return HostLibrary::read(&shipped);
    }
    if Path::new(WORKSPACE_MANIFEST).is_file() {
        return build_library_from_checkout(target);
    }
    install_library(target)
}

/// The directory of the hosts shipped for `target`.
fn shipped(target: &str) -> Result<PathBuf, Error> {
    let executable = env::current_exe().map_err(|error| {
        Error::new(
            ErrorKind::Configuration,
            format!("cannot locate the hyperpane executable: {error}"),
            "pass a prebuilt host with --host-binary",
        )
    })?;
    let bin = executable
        .parent()
        .expect("an executable's path names a file inside a directory");
    Ok(bin.join(SHIPPED_HOSTS).join(target))
}

fn build_executable(target: &str) -> Result<PathBuf, Error> {
    let building = report::step(&format!("Building {HOST_BINARY} for {target}"));
    let output = tool::capture(
        cargo()
            .args(["build", "--release", "--locked", "--quiet"])
            .args(["--message-format", "json-render-diagnostics"])
            .args(["--manifest-path", WORKSPACE_MANIFEST])
            .args([
                "--package",
                HOST_PACKAGE,
                "--bin",
                HOST_BINARY,
                "--target",
                target,
            ]),
        ErrorKind::Toolchain,
        HOST_REMEDY,
    )?;
    let executable = built_file(&output, "executable", |path| path.ends_with(HOST_BINARY))?;
    building.done(&format!("Built {HOST_BINARY}"));
    Ok(executable)
}

/// Builds the host library from the checkout and saves its link flags beside
/// it, where the release archive takes both from.
fn build_library_from_checkout(target: &str) -> Result<HostLibrary, Error> {
    let building = report::step(&format!("Building {HOST_BINARY} for {target}"));
    let library = build_library(
        cargo()
            .args(["rustc", "--locked", "--package", HOST_PACKAGE])
            .args(["--manifest-path", WORKSPACE_MANIFEST]),
        target,
    )?;
    library.write_link_flags()?;
    building.done(&format!("Built {HOST_BINARY}"));
    Ok(library)
}

/// Completes `cargo rustc` for one package into a static library build for
/// `target`. rustc prints the library's link flags as a note on standard
/// error.
fn build_library(cargo: &mut Command, target: &str) -> Result<HostLibrary, Error> {
    let output = tool::run(
        cargo
            .args(["--lib", "--release", "--quiet", "--color", "never"])
            .args(["--crate-type", "staticlib", "--target", target])
            .args(["--message-format", "json-render-diagnostics"])
            .args(["--", "--print", "native-static-libs"])
            .stderr(Stdio::piped()),
        ErrorKind::Toolchain,
        HOST_REMEDY,
    )?;
    let archive = built_file(
        &String::from_utf8_lossy(&output.stdout),
        "static library",
        |path| path.extension().is_some_and(|extension| extension == "a"),
    )?;
    Ok(HostLibrary {
        archive,
        link_flags: link_flags(&String::from_utf8_lossy(&output.stderr))?,
    })
}

/// The last file Cargo reports building in `output` that `wanted` accepts.
fn built_file(
    output: &str,
    description: &str,
    wanted: impl Fn(&Path) -> bool,
) -> Result<PathBuf, Error> {
    let mut found = None;
    for line in output.lines() {
        let message = serde_json::from_str(line).map_err(|error| {
            Error::new(
                ErrorKind::Toolchain,
                format!("cannot read Cargo's build output: {error}"),
                "pass a prebuilt host with --host-binary",
            )
        })?;
        if let CargoMessage::CompilerArtifact { filenames } = message {
            found = filenames
                .into_iter()
                .filter(|path| wanted(path))
                .last()
                .or(found);
        }
    }
    found.ok_or_else(|| {
        Error::new(
            ErrorKind::Toolchain,
            format!("Cargo built no {HOST_BINARY} {description}"),
            "pass a prebuilt host with --host-binary",
        )
    })
}

/// The arguments from the `note: native-static-libs:` line of rustc's
/// output: one per word, so that `-framework WebKit` stays two arguments.
fn link_flags(stderr: &str) -> Result<Vec<String>, Error> {
    let flags = stderr
        .lines()
        .find_map(|line| line.strip_prefix(NATIVE_LIBRARIES))
        .ok_or_else(|| {
            Error::new(
                ErrorKind::Toolchain,
                format!("Cargo's output has no `{NATIVE_LIBRARIES}` line for the host library"),
                "build with Rust 1.85 or later, or pass a prebuilt host library with \
                    --host-binary and its .link file beside it",
            )
        })?;
    Ok(flags.split_whitespace().map(str::to_owned).collect())
}

/// Installs once per version and target; later runs reuse the installation.
fn install_executable(target: &str) -> Result<PathBuf, Error> {
    let root = installed(target)?;
    let executable = root.join("bin").join(HOST_BINARY);
    if executable.is_file() {
        return Ok(executable);
    }
    let installing = report::step(&format!(
        "Installing {HOST_BINARY} {VERSION} for {target} from crates.io"
    ));
    tool::capture(
        cargo()
            .args(["install", "--locked", "--quiet", HOST_PACKAGE])
            .args(["--version", &format!("={VERSION}")])
            .args(["--bin", HOST_BINARY, "--target", target, "--root"])
            .arg(&root),
        ErrorKind::Toolchain,
        HOST_REMEDY,
    )?;
    installing.done(&format!("Installed {HOST_BINARY}"));
    Ok(executable)
}

/// `cargo install` installs executables only, so the library is built from a
/// generated crate that depends on [`HOST_PACKAGE`] at this CLI's version.
/// Installs once per version and target, like [`install_executable`].
fn install_library(target: &str) -> Result<HostLibrary, Error> {
    let root = installed(target)?;
    let archive = root.join(HOST_LIBRARY);
    if archive.is_file() {
        return HostLibrary::read(&archive);
    }
    let installing = report::step(&format!(
        "Installing {HOST_BINARY} {VERSION} for {target} from crates.io"
    ));
    let manifest = root.join("Cargo.toml");
    write_wrapper(&root, &manifest).map_err(|error| cannot_write(&root, &error))?;
    let built = build_library(
        cargo().arg("rustc").arg("--manifest-path").arg(&manifest),
        target,
    )?;
    let library = HostLibrary {
        archive,
        link_flags: built.link_flags,
    };
    library.write_link_flags()?;
    fs::copy(&built.archive, &library.archive)
        .map_err(|error| cannot_write(&library.archive, &error))?;
    installing.done(&format!("Installed {HOST_BINARY}"));
    Ok(library)
}

fn write_wrapper(root: &Path, manifest: &Path) -> io::Result<()> {
    let source = root.join("src");
    fs::create_dir_all(&source)?;
    fs::write(source.join("lib.rs"), WRAPPER_SOURCE)?;
    fs::write(
        manifest,
        format!(
            r#"[package]
name = "{WRAPPER_PACKAGE}"
version = "{VERSION}"
edition = "2024"

[lib]
crate-type = ["staticlib"]

[dependencies]
{HOST_PACKAGE} = "={VERSION}"
"#
        ),
    )
}

/// Where hosts from crates.io for `target` are installed.
fn installed(target: &str) -> Result<PathBuf, Error> {
    let home = env::var_os("HOME").ok_or_else(|| {
        Error::new(
            ErrorKind::Configuration,
            "HOME is not set, so there is nowhere to install the host",
            "set HOME, or pass a prebuilt host with --host-binary",
        )
    })?;
    Ok(PathBuf::from(home)
        .join(INSTALLED_HOSTS)
        .join(VERSION)
        .join(target))
}

fn cannot_write(path: &Path, error: &io::Error) -> Error {
    Error::new(
        ErrorKind::Toolchain,
        format!("cannot write {}: {error}", path.display()),
        "check that the directory is writable and has free space",
    )
}

/// Cargo with the iOS deployment target set; builds for macOS ignore it.
fn cargo() -> Command {
    let mut cargo = Command::new("cargo");
    cargo
        .env("IPHONEOS_DEPLOYMENT_TARGET", MINIMUM_IOS)
        .stderr(Stdio::inherit());
    cargo
}

#[cfg(test)]
mod tests {
    use super::link_flags;
    use hyperpane_core::{Error, ErrorKind};

    #[test]
    fn link_flags_are_read_from_cargo_output() {
        let note = "note: link against the following native artifacts when linking against \
            this static library. The order and any duplication can be significant on some \
            platforms\n\nnote: native-static-libs: -framework WebKit -liconv -lobjc -lSystem\n";
        let flags = ["-framework", "WebKit", "-liconv", "-lobjc", "-lSystem"];
        let missing = Error::new(
            ErrorKind::Toolchain,
            "Cargo's output has no `note: native-static-libs:` line for the host library",
            "build with Rust 1.85 or later, or pass a prebuilt host library with \
                --host-binary and its .link file beside it",
        );
        for (stderr, expected) in [
            (note, Ok(flags.map(str::to_owned).to_vec())),
            ("warning: unused import\n", Err(missing)),
        ] {
            assert_eq!(link_flags(stderr), expected);
        }
    }
}
