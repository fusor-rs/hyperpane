use block2::RcBlock;
use dispatch2::DispatchQueue;
use hyperpane_core::{
    Error, ErrorKind,
    bridge::{self, CallId, NativeCall},
};
use objc2::{rc::Retained, runtime::Bool};
use objc2_foundation::{NSError, NSString};
use objc2_local_authentication::{LABiometryType, LAContext, LAError, LAPolicy};
use serde::Deserialize;
use serde_json::{Value, json};
use std::cell::RefCell;

const CALLS_REMEDY: &str =
    "use the calls and arguments docs/capabilities.md lists under \"Biometrics\"";
/// Face ID or Touch ID alone; the page offers its own fallback.
const POLICY: LAPolicy = LAPolicy::DeviceOwnerAuthenticationWithBiometrics;

#[derive(Deserialize)]
struct Authentication {
    reason: String,
}

thread_local! {
    /// The contexts of the `biometrics.authenticate` calls that wait for the
    /// person: LAContext.h cancels an evaluation whose context is deallocated.
    static EVALUATING: RefCell<Vec<(CallId, Retained<LAContext>)>> =
        const { RefCell::new(Vec::new()) };
}

/// Runs a `biometrics.*` call; `biometrics.authenticate` answers once the
/// person does.
pub(crate) fn call(call: &NativeCall) {
    match call.name.as_str() {
        "biometrics.status" => bridge::answer(call.id, Ok(status())),
        "biometrics.authenticate" => {
            let started = call
                .arguments(CALLS_REMEDY)
                .and_then(|Authentication { reason }| authenticate(call.id, &reason));
            if let Err(error) = started {
                bridge::answer(call.id, Err(error));
            }
        }
        _ => bridge::answer(call.id, Err(call.unknown(CALLS_REMEDY))),
    }
}

fn status() -> Value {
    // SAFETY: a new context has no state to share.
    let context = unsafe { LAContext::new() };
    // SAFETY: the context answers for this app, on the main thread.
    let available = unsafe { context.canEvaluatePolicy_error(POLICY) };
    // SAFETY: canEvaluatePolicy:error: has set the biometry type.
    let biometry = match unsafe { context.biometryType() } {
        LABiometryType::FaceID => "faceID",
        LABiometryType::TouchID => "touchID",
        LABiometryType::OpticID => "opticID",
        _ => "none",
    };
    json!({
        "available": available.is_ok(),
        "biometry": biometry,
        "error": available.err().map(|error| error_name(&error)),
    })
}

/// LocalAuthentication runs the reply on a queue of its own.
fn authenticate(id: CallId, reason: &str) -> Result<(), Error> {
    // LAContext.h: an empty reason raises NSInvalidArgumentException, which ends the app.
    if reason.is_empty() {
        return Err(Error::new(
            ErrorKind::Capability,
            "biometrics.authenticate needs a reason that is not empty",
            CALLS_REMEDY,
        ));
    }
    let reply = RcBlock::new(move |authenticated: Bool, error: *mut NSError| {
        // SAFETY: LocalAuthentication passes nil or an NSError that lives while the reply runs.
        let error = unsafe { error.as_ref() };
        let outcome = json!({
            "authenticated": authenticated.as_bool(),
            "error": error.map(error_name),
            "message": error.map(|error| error.localizedDescription().to_string()),
        });
        DispatchQueue::main().exec_async(move || answered(id, outcome));
    });
    // SAFETY: a new context has no state to share.
    let context = unsafe { LAContext::new() };
    // SAFETY: the reply captures only the call's identifier, which is Send.
    unsafe {
        context.evaluatePolicy_localizedReason_reply(POLICY, &NSString::from_str(reason), &reply);
    }
    EVALUATING.with_borrow_mut(|contexts| contexts.push((id, context)));
    Ok(())
}

/// Answers call `id`, on the main thread, and lets go of its context.
fn answered(id: CallId, outcome: Value) {
    EVALUATING.with_borrow_mut(|contexts| contexts.retain(|(call, _)| *call != id));
    bridge::answer(id, Ok(outcome));
}

/// The name of a LocalAuthentication error, as `LAError.h` spells it.
fn error_name(error: &NSError) -> &'static str {
    match LAError(error.code()) {
        LAError::AuthenticationFailed => "authenticationFailed",
        LAError::UserCancel => "userCancel",
        LAError::UserFallback => "userFallback",
        LAError::SystemCancel => "systemCancel",
        LAError::PasscodeNotSet => "passcodeNotSet",
        LAError::BiometryNotAvailable => "biometryNotAvailable",
        LAError::BiometryNotEnrolled => "biometryNotEnrolled",
        LAError::BiometryLockout => "biometryLockout",
        LAError::AppCancel => "appCancel",
        LAError::InvalidContext => "invalidContext",
        LAError::NotInteractive => "notInteractive",
        _ => "failed",
    }
}
