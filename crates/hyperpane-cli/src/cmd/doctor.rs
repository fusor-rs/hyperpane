use crate::{project, report};
use clap::Args;
use hyperpane_core::{Error, ErrorKind};
use hyperpane_utils::{tool::output, version::at_least};
use hyperpane_xcode::{Check, IOS_DEVICE_TARGET, IOS_SIMULATOR_TARGET};
use std::process::Command;

/// The first fusor release that marks shared-memory publications with
/// `.fusor-worker-headers.json`.
const MINIMUM_FUSOR: &[u32] = &[0, 1, 2];

const CHECKS: [Check; 2] = [
    Check {
        name: "Rust iOS targets",
        probe: rust_targets,
        remedy: "rustup target add aarch64-apple-ios-sim aarch64-apple-ios",
    },
    Check {
        name: "fusor CLI",
        probe: fusor_version,
        remedy: "cargo install fusor-cli --locked",
    },
];

#[derive(Args)]
pub(crate) struct Doctor;

impl Doctor {
    /// Prints one line per check and fails when any check fails.
    pub(super) fn run(self) -> Result<(), Error> {
        report::banner("doctor");
        let mut failed = 0;
        for check in hyperpane_xcode::CHECKS.iter().chain(&CHECKS) {
            let outcome = (check.probe)();
            report::check(check.name, &outcome, check.remedy);
            failed += usize::from(outcome.is_err());
        }
        if failed == 0 {
            return Ok(());
        }
        Err(Error::new(
            ErrorKind::Toolchain,
            format!(
                "{failed} of {} checks failed",
                hyperpane_xcode::CHECKS.len() + CHECKS.len()
            ),
            "run the commands shown after each failed check",
        ))
    }
}

fn rust_targets() -> Result<String, String> {
    let installed = output(Command::new("rustup").args(["target", "list", "--installed"]))?;
    let missing: Vec<_> = [IOS_SIMULATOR_TARGET, IOS_DEVICE_TARGET]
        .into_iter()
        .filter(|target| !installed.lines().any(|line| line == *target))
        .collect();
    if missing.is_empty() {
        return Ok(format!("{IOS_SIMULATOR_TARGET}, {IOS_DEVICE_TARGET}"));
    }
    Err(format!("missing {}", missing.join(", ")))
}

fn fusor_version() -> Result<String, String> {
    at_least(&output(project::fusor().arg("--version"))?, MINIMUM_FUSOR)
}
