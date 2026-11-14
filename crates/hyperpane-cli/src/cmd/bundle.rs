use super::{AppOptions, HostOptions};
use crate::{host, project::Project, report};
use clap::Args;
use hyperpane_core::{Error, HOST_BINARY, Source};
use hyperpane_xcode::{AD_HOC, App, Platform, Signing, ipa};
use std::path::{Path, PathBuf};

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
    /// The code-signing identity for --device, by name or SHA-1 hash; `-`
    /// signs ad hoc, which no device installs
    #[arg(long, requires = "device", default_value = AD_HOC)]
    identity: String,
    /// The provisioning profile to embed in a --device bundle
    #[arg(long, requires = "device")]
    profile: Option<PathBuf>,
    /// Also package the device bundle as <name>.ipa, for distribution
    #[arg(long, requires = "device")]
    ipa: bool,
    /// The directory that receives <name>.app
    #[arg(long)]
    out: PathBuf,
    #[command(flatten)]
    app: AppOptions,
    #[command(flatten)]
    host: HostOptions,
}

impl Bundle {
    pub(super) fn run(self) -> Result<(), Error> {
        let platform = if self.device {
            Platform::Device(Signing {
                identity: self.identity,
                profile: self.profile,
            })
        } else {
            Platform::Simulator
        };
        report::banner(&format!("{platform} bundle"));
        let (dist, declaration) = self.project.built()?;
        let app = self.app.declared(declaration);
        let host_binary = self.host.host_binary.as_deref();
        let source = Source::Publication(dist);
        let bundle = ios(&source, &app, host_binary, &platform, &self.out)?;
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

/// Assembles `<name>.app` in `out` with the pages' `source`, replacing an app
/// that hyperpane assembled there before, links the host for `platform` into
/// it and, for a device, signs it. Returns the bundle's absolute path.
pub(super) fn ios(
    source: &Source,
    app: &App,
    host_binary: Option<&Path>,
    platform: &Platform,
    out: &Path,
) -> Result<PathBuf, Error> {
    let bundle = hyperpane_xcode::Bundle::new(source, app, platform, out)?;
    let target = platform.rust_target();
    let library = host::library(host_binary, target)?;
    let assembling = report::step(&format!("Assembling {}.app", app.name));
    bundle.assemble()?;
    assembling.done(&format!("Assembled {}.app", app.name));
    let linking = report::step(&format!("Linking {HOST_BINARY} for {target}"));
    bundle.link(&library)?;
    linking.done(&format!("Linked {HOST_BINARY}"));
    if let Platform::Device(signing) = platform {
        let signing_step = report::step(&format!("Signing {}.app", app.name));
        bundle.sign(signing)?;
        signing_step.done(&format!("Signed {}.app", app.name));
    }
    Ok(bundle.path().to_path_buf())
}
