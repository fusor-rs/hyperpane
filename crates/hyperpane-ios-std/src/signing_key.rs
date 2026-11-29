use crate::answer_on_main;
use hyperpane_core::{
    Error, ErrorKind,
    bridge::{self, CallId, NativeCall},
};
use objc2::rc::Retained;
use objc2_core_foundation::{
    CFBoolean, CFData, CFDictionary, CFError, CFNumber, CFRetained, CFString, CFType,
};
use objc2_foundation::{NSData, NSDataBase64EncodingOptions, NSString};
use objc2_local_authentication::LAContext;
use objc2_security::{
    SecAccessControl, SecAccessControlCreateFlags, SecItemCopyMatching, SecItemDelete, SecKey,
    errSecItemNotFound, errSecSuccess, kSecAttrAccessControl,
    kSecAttrAccessibleWhenUnlockedThisDeviceOnly, kSecAttrApplicationTag, kSecAttrIsPermanent,
    kSecAttrKeySizeInBits, kSecAttrKeyType, kSecAttrKeyTypeECSECPrimeRandom, kSecAttrTokenID,
    kSecAttrTokenIDSecureEnclave, kSecClass, kSecClassKey,
    kSecKeyAlgorithmECDSASignatureMessageX962SHA256, kSecPrivateKeyAttrs, kSecReturnRef,
    kSecUseAuthenticationContext,
};
use serde::Deserialize;
use serde_json::json;
use std::{
    ptr::{self, NonNull},
    thread,
};

const CALLS_REMEDY: &str =
    "use the calls and arguments docs/capabilities.md lists under \"Signing key\"";
/// What every signature covers before the page's data, so a signature
/// made for one origin is never valid for another.
const DOMAIN: &str = "hyperpane-signing-key";
const TAG_PREFIX: &str = "hyperpane.signing-key.";
const KEY_BITS: i32 = 256;

#[derive(Deserialize)]
struct Signing {
    data: String,
    reason: String,
}

/// Runs a `signingKey.*` call. Each runs on a thread of its own, since
/// signing waits for the person's face.
pub(crate) fn call(call: &NativeCall) {
    let (id, origin) = (call.id, call.origin.clone());
    match call.name.as_str() {
        "signingKey.publicKey" => answer_later(id, move || {
            public_key(&origin).map(|key| json!({ "publicKey": key }))
        }),
        "signingKey.sign" => match call.arguments::<Signing>(CALLS_REMEDY) {
            Ok(signing) => answer_later(id, move || {
                sign(&origin, &signing).map(|signature| json!({ "signature": signature }))
            }),
            Err(error) => bridge::answer(id, Err(error)),
        },
        "signingKey.delete" => answer_later(id, move || delete(&origin).map(|()| json!(null))),
        _ => bridge::answer(id, Err(call.unknown(CALLS_REMEDY))),
    }
}

fn answer_later(
    id: CallId,
    work: impl FnOnce() -> Result<serde_json::Value, Error> + Send + 'static,
) {
    thread::spawn(move || answer_on_main(id, work()));
}

/// The origin's key, made the first time: a P-256 key in the Secure Enclave,
/// usable only on this device, only after the faces or fingers enrolled now.
fn key(origin: &str) -> Result<CFRetained<SecKey>, Error> {
    if let Some(key) = find(origin, None)? {
        return Ok(key);
    }
    create(origin)
}

fn tag(origin: &str) -> CFRetained<CFData> {
    CFData::from_bytes(format!("{TAG_PREFIX}{origin}").as_bytes())
}

fn find(origin: &str, prompt: Option<&str>) -> Result<Option<CFRetained<SecKey>>, Error> {
    let tag = tag(origin);
    let context = prompt.map(asking);
    // SAFETY: Security exports its constants as immutable CFStrings for the process's life.
    let mut entries: Vec<(&CFString, &CFType)> = unsafe {
        vec![
            (kSecClass, kSecClassKey.as_ref()),
            (kSecAttrApplicationTag, tag.as_ref()),
            (kSecAttrKeyType, kSecAttrKeyTypeECSECPrimeRandom.as_ref()),
            (kSecReturnRef, CFBoolean::new(true).as_ref()),
        ]
    };
    if let Some(context) = &context {
        // SAFETY: LAContext is toll-free bridged to the CFType Security expects for
        // kSecUseAuthenticationContext, and outlives the query.
        let context = unsafe { &*Retained::as_ptr(context).cast::<CFType>() };
        // SAFETY: as above.
        entries.push((unsafe { kSecUseAuthenticationContext }, context));
    }
    let (keys, values): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
    let query = CFDictionary::from_slices(&keys, &values);
    let mut result: *const CFType = ptr::null();
    // SAFETY: the query maps CFString keys to CFType values, and `result` is a valid place.
    let status = unsafe { SecItemCopyMatching(query.as_opaque(), &mut result) };
    if status == errSecItemNotFound {
        return Ok(None);
    }
    if status != errSecSuccess {
        return Err(failure("finding the key", status));
    }
    let key = NonNull::new(result.cast_mut().cast::<SecKey>())
        .ok_or_else(|| failure("finding the key", status))?;
    // SAFETY: SecItemCopyMatching succeeded and gave a +1 reference to the key.
    Ok(Some(unsafe { CFRetained::from_raw(key) }))
}

/// A context that asks for the person's face with `reason` when the key is used.
fn asking(reason: &str) -> Retained<LAContext> {
    // SAFETY: a new context has no state to share.
    let context = unsafe { LAContext::new() };
    // SAFETY: the context is new and the reason a valid string.
    unsafe { context.setLocalizedReason(&NSString::from_str(reason)) };
    context
}

fn create(origin: &str) -> Result<CFRetained<SecKey>, Error> {
    let flags = SecAccessControlCreateFlags::PrivateKeyUsage
        | SecAccessControlCreateFlags::BiometryCurrentSet;
    let mut error: *mut CFError = ptr::null_mut();
    // SAFETY: the protection is one of Security's constants, and `error` a valid place.
    let access = unsafe {
        SecAccessControl::with_flags(
            None,
            kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
            flags,
            &mut error,
        )
    }
    .ok_or_else(|| cf_failure("making the key's access control", error))?;
    let tag = tag(origin);
    let bits = CFNumber::new_i32(KEY_BITS);
    // SAFETY: Security exports its constants as immutable CFStrings for the process's life.
    let private: CFRetained<CFDictionary<CFString, CFType>> = unsafe {
        CFDictionary::from_slices(
            &[
                kSecAttrIsPermanent,
                kSecAttrApplicationTag,
                kSecAttrAccessControl,
            ],
            &[CFBoolean::new(true).as_ref(), tag.as_ref(), access.as_ref()],
        )
    };
    // SAFETY: as above.
    let mut entries: Vec<(&CFString, &CFType)> = unsafe {
        vec![
            (kSecAttrKeyType, kSecAttrKeyTypeECSECPrimeRandom.as_ref()),
            (kSecAttrKeySizeInBits, bits.as_ref()),
            (kSecPrivateKeyAttrs, private.as_ref()),
        ]
    };
    // The Simulator has no Secure Enclave; there the key is a keychain key
    // under the same access control.
    if !cfg!(target_abi = "sim") {
        // SAFETY: as above.
        entries.push(unsafe { (kSecAttrTokenID, kSecAttrTokenIDSecureEnclave.as_ref()) });
    }
    let (keys, values): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
    let parameters = CFDictionary::from_slices(&keys, &values);
    // SAFETY: the parameters map CFString keys to CFType values, and `error` is a valid place.
    unsafe { SecKey::new_random_key(parameters.as_opaque(), &mut error) }
        .ok_or_else(|| cf_failure("making the key", error))
}

/// The public key, in ANSI X9.63 form (`04 || X || Y`), in base64.
fn public_key(origin: &str) -> Result<String, Error> {
    let key = key(origin)?;
    // SAFETY: the key is a valid private key, whose public half SecKeyCopyPublicKey returns.
    let public = unsafe { key.public_key() }
        .ok_or_else(|| failure("reading the public key", errSecSuccess))?;
    let mut error: *mut CFError = ptr::null_mut();
    // SAFETY: the key is valid and `error` a valid place.
    let bytes = unsafe { public.external_representation(&mut error) }
        .ok_or_else(|| cf_failure("reading the public key", error))?;
    Ok(base64(&bytes.to_vec()))
}

/// An ECDSA signature with SHA-256, DER-encoded in base64, over
/// `hyperpane-signing-key\n<origin>\n<data>`, after the person's face.
fn sign(origin: &str, signing: &Signing) -> Result<String, Error> {
    let key = find(origin, Some(&signing.reason))?.ok_or_else(|| {
        Error::new(
            ErrorKind::Capability,
            "this page has no signing key yet",
            "call signingKey.publicKey first, which makes it",
        )
    })?;
    let message = CFData::from_bytes(format!("{DOMAIN}\n{origin}\n{}", signing.data).as_bytes());
    let mut error: *mut CFError = ptr::null_mut();
    // SAFETY: the key, the algorithm constant and the data are valid, and `error` a valid place.
    let signature = unsafe {
        key.signature(
            kSecKeyAlgorithmECDSASignatureMessageX962SHA256,
            &message,
            &mut error,
        )
    }
    .ok_or_else(|| cf_failure("signing", error))?;
    Ok(base64(&signature.to_vec()))
}

/// Deleting a key that is not there succeeds.
fn delete(origin: &str) -> Result<(), Error> {
    let tag = tag(origin);
    // SAFETY: Security exports its constants as immutable CFStrings for the process's life.
    let query: CFRetained<CFDictionary<CFString, CFType>> = unsafe {
        CFDictionary::from_slices(
            &[kSecClass, kSecAttrApplicationTag],
            &[kSecClassKey.as_ref(), tag.as_ref()],
        )
    };
    // SAFETY: the query maps CFString keys to CFType values.
    let status = unsafe { SecItemDelete(query.as_opaque()) };
    if status == errSecSuccess || status == errSecItemNotFound {
        return Ok(());
    }
    Err(failure("deleting the key", status))
}

fn base64(bytes: &[u8]) -> String {
    NSData::with_bytes(bytes)
        .base64EncodedStringWithOptions(NSDataBase64EncodingOptions::empty())
        .to_string()
}

fn failure(doing: &str, status: i32) -> Error {
    Error::new(
        ErrorKind::Capability,
        format!("{doing} failed with OSStatus {status}"),
        "look up the OSStatus in Security's SecBase.h",
    )
}

/// The error Security reported through `error`, which it set when it failed.
fn cf_failure(doing: &str, error: *mut CFError) -> Error {
    let Some(error) = NonNull::new(error) else {
        return failure(doing, errSecSuccess);
    };
    // SAFETY: Security handed over a +1 reference to the error.
    let error = unsafe { CFRetained::from_raw(error) };
    // The person cancelling or failing Face ID is the common case here.
    Error::new(
        ErrorKind::Capability,
        format!("{doing} failed with CFError {}", error.code()),
        "try again; signing needs the face or finger enrolled when the key was made",
    )
}
