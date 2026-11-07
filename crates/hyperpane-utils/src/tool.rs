use hyperpane_core::{Error, ErrorKind};
use std::process::{Command, Output};

/// Runs `command` to completion and returns its standard output.
pub fn capture(command: &mut Command, kind: ErrorKind, remedy: &str) -> Result<String, Error> {
    let output = run(command, kind, remedy)?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Runs `command` to completion and returns what it wrote, unless it failed.
pub fn run(command: &mut Command, kind: ErrorKind, remedy: &str) -> Result<Output, Error> {
    let output = command.output().map_err(|error| {
        Error::new(
            kind,
            format!("cannot run {}: {error}", describe(command)),
            remedy,
        )
    })?;
    if !output.status.success() {
        return Err(Error::new(
            kind,
            format!(
                "{} failed with {}: {}",
                describe(command),
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            ),
            remedy,
        ));
    }
    Ok(output)
}

pub fn describe(command: &Command) -> String {
    let words: Vec<_> = std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|word| word.to_string_lossy())
        .collect();
    format!("`{}`", words.join(" "))
}

/// Runs `command` and returns its trimmed standard output, or what went wrong
/// as a message.
pub fn output(command: &mut Command) -> Result<String, String> {
    capture(command, ErrorKind::Toolchain, "")
        .map(|stdout| stdout.trim().to_owned())
        .map_err(|error| error.message)
}
