// On iOS the library exports `main`, which this executable links.
#![cfg_attr(target_os = "ios", no_main)]

#[cfg(target_os = "ios")]
use hyperpane_shell as _;

#[cfg(not(target_os = "ios"))]
fn main() -> std::process::ExitCode {
    hyperpane_shell::start()
}
