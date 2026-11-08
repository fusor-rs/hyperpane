use std::{
    env, io,
    path::{Path, PathBuf},
};

pub(crate) const BIN: &str = "bin";
/// A release archive, and `install.sh`, put `hosts/<target>/` beside `bin/`.
const HOSTS: &str = "hosts";
const CARGO_RECORD: &str = ".crates.toml";

/// How this executable was installed, and so how to replace it.
pub(crate) enum Installation {
    /// By `install.sh`, into this directory.
    Release(PathBuf),
    /// By `cargo install`, into this root.
    Cargo(PathBuf),
}

/// This executable with symlinks resolved, so that a link to an installed
/// `hyperpane` finds the installation it links to.
pub(crate) fn executable() -> io::Result<PathBuf> {
    env::current_exe()?.canonicalize()
}

pub(crate) fn shipped_hosts(executable: &Path, target: &str) -> PathBuf {
    let bin = executable
        .parent()
        .expect("an executable's path names a file inside a directory");
    bin.join("..").join(HOSTS).join(target)
}

/// `install.sh` installs into `<root>/bin` beside `<root>/hosts`; `cargo
/// install` into `<root>/bin` beside `<root>/.crates.toml`.
pub(crate) fn installation(executable: &Path) -> Option<Installation> {
    let root = executable
        .parent()
        .filter(|directory| directory.ends_with(BIN))?
        .parent()?;
    if root.join(CARGO_RECORD).is_file() {
        return Some(Installation::Cargo(root.to_path_buf()));
    }
    if root.join(HOSTS).is_dir() {
        return Some(Installation::Release(root.to_path_buf()));
    }
    None
}
