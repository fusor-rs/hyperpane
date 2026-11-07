mod app;
mod push;
mod scene;
mod widget;

use crate::{Capability, Error, ErrorKind, bridge::NativeCall};
pub(crate) use app::run;
use serde::de::DeserializeOwned;

/// Runs a capability's call, which answers through `bridge::answer`.
pub(crate) fn call(call: &NativeCall) {
    match call.capability {
        Capability::Push => push::call(call),
        Capability::Widget => widget::call(call),
    }
}

/// The call's arguments; `remedy` names where its capability's calls are listed.
fn arguments<T: DeserializeOwned>(call: &NativeCall, remedy: &str) -> Result<T, Error> {
    T::deserialize(&call.args).map_err(|error| {
        Error::new(
            ErrorKind::Capability,
            format!("{} has invalid arguments: {error}", call.name),
            remedy,
        )
    })
}

/// A call its capability does not have; `remedy` names where its calls are listed.
fn unknown_call(call: &NativeCall, remedy: &str) -> Error {
    Error::new(
        ErrorKind::Capability,
        format!("the host has no call named {:?}", call.name),
        remedy,
    )
}
