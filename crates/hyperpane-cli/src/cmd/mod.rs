mod bundle;
mod doctor;
mod run;
mod upgrade;

use crate::project::Declaration;
use clap::{Args, Parser, Subcommand};
use hyperpane_core::{DEFAULT_NAME, Error};
use hyperpane_xcode::IosDeclaration;
use std::path::PathBuf;

const DEFAULT_BUNDLE_ID: &str = "build.fusor.hyperpane";

#[derive(Parser)]
#[command(
    name = "hyperpane",
    version,
    about = "Run fusor applications as macOS and iOS apps",
    after_help = "Examples:\n  hyperpane run\n  hyperpane run --ios\n  hyperpane run --dist dist\n  hyperpane run --url http://127.0.0.1:4173/"
)]
pub(crate) struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Build the fusor application and show it in a macOS window, or in the iOS
    /// Simulator with --ios
    Run(run::Run),
    /// Build the fusor application and assemble its iOS app, for the
    /// Simulator or with --device for devices, without launching it
    Bundle(bundle::Bundle),
    /// Check the tools that iOS builds need
    Doctor(doctor::Doctor),
    /// Upgrade to the latest release
    Upgrade(upgrade::Upgrade),
}

/// The app's identity and what the host loads into it, shared by `run` and
/// `bundle`.
#[derive(Args)]
pub(crate) struct AppOptions {
    #[arg(
        long,
        help = format!(
            "The app's name [default: `name` in [package.metadata.hyperpane], or {DEFAULT_NAME}]"
        )
    )]
    name: Option<String>,
    #[arg(
        long,
        requires = "ios",
        help = format!(
            "The app's bundle identifier [default: `bundle-id` in \
                [package.metadata.hyperpane], or {DEFAULT_BUNDLE_ID}]"
        )
    )]
    bundle_id: Option<String>,
    /// A JavaScript file to inject into every page; repeatable
    #[arg(long = "script")]
    scripts: Vec<PathBuf>,
    /// Use this host instead of building one from this checkout: the
    /// executable on macOS, the static library with its .link file beside it
    /// for iOS
    #[arg(long)]
    host_binary: Option<PathBuf>,
}

/// The app `run` and `bundle` build: the options given, then what the
/// application declares, then the defaults.
pub(crate) struct App {
    pub(crate) name: String,
    pub(crate) bundle_id: String,
    pub(crate) scripts: Vec<PathBuf>,
    pub(crate) host_binary: Option<PathBuf>,
    pub(crate) ios: IosDeclaration,
}

impl AppOptions {
    pub(crate) fn declared(self, declaration: Declaration) -> App {
        App {
            name: self
                .name
                .or(declaration.name)
                .unwrap_or_else(|| DEFAULT_NAME.to_owned()),
            bundle_id: self
                .bundle_id
                .or(declaration.bundle_id)
                .unwrap_or_else(|| DEFAULT_BUNDLE_ID.to_owned()),
            scripts: self.scripts,
            host_binary: self.host_binary,
            ios: declaration.ios,
        }
    }
}

impl Cli {
    pub(crate) fn run(self) -> Result<(), Error> {
        match self.command {
            Command::Run(command) => command.run(),
            Command::Bundle(command) => command.run(),
            Command::Doctor(command) => command.run(),
            Command::Upgrade(command) => command.run(),
        }
    }
}
