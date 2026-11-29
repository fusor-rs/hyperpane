use block2::DynBlock;
use hyperpane_core::{
    AppOrigins, Error, ErrorKind,
    bridge::{self, NativeCall},
};
use objc2::{class, msg_send, rc::Retained};
use objc2_core_foundation::{CFArray, CFRetained};
use objc2_foundation::{
    NSInteger, NSString, NSURLAuthenticationChallenge, NSURLAuthenticationMethodServerTrust,
    NSURLCredential, NSURLSessionAuthChallengeDisposition, NSUserDefaults,
};
use objc2_security::{SecCertificate, SecTrust, errSecSuccess};
use serde::Deserialize;
use serde_json::Value;
use std::{
    ffi::c_void,
    ptr::{self, NonNull},
};

const CALLS_REMEDY: &str = "use the calls and arguments docs/capabilities.md lists under \"Trust\"";
/// What the key of an origin's pin in the app's defaults begins with.
const PIN_KEY_PREFIX: &str = "hyperpane.trust.";
const HTTPS: &str = "https://";
const DEFAULT_PORT: NSInteger = 443;
const SHA256_LENGTH: usize = 32;

// CommonCrypto/CommonDigest.h, in libSystem.
unsafe extern "C" {
    fn CC_SHA256(data: *const c_void, length: u32, digest: *mut u8) -> *mut u8;
}

/// What WebKit hands a server-trust decision to.
pub type ChallengeHandler =
    DynBlock<dyn Fn(NSURLSessionAuthChallengeDisposition, *mut NSURLCredential)>;

#[derive(Deserialize)]
struct Pin {
    origin: String,
    fingerprint: String,
}

/// Runs a `trust.*` call, which answers at once.
pub(crate) fn call(call: &NativeCall) {
    let result = match call.name.as_str() {
        "trust.pin" => call.arguments(CALLS_REMEDY).and_then(|pin: Pin| pin.keep()),
        _ => Err(call.unknown(CALLS_REMEDY)),
    };
    bridge::answer(call.id, result.map(|()| Value::Null));
}

impl Pin {
    /// Keeps the fingerprint for the origin, as lowercase hexadecimal.
    fn keep(&self) -> Result<(), Error> {
        let fingerprint: String = self
            .fingerprint
            .chars()
            .filter(|character| *character != ':')
            .collect::<String>()
            .to_ascii_lowercase();
        let hexadecimal = fingerprint.bytes().all(|byte| byte.is_ascii_hexdigit());
        if fingerprint.len() != 2 * SHA256_LENGTH || !hexadecimal {
            return Err(Error::new(
                ErrorKind::Capability,
                format!("{:?} is not a SHA-256 fingerprint", self.fingerprint),
                "pass the certificate's SHA-256 as 64 hexadecimal digits, with or without colons",
            ));
        }
        let value = NSString::from_str(&fingerprint);
        let defaults = NSUserDefaults::standardUserDefaults();
        // SAFETY: an NSString is a property-list object, which NSUserDefaults stores.
        unsafe { defaults.setObject_forKey(Some(&value), &pin_key(&self.origin)) };
        Ok(())
    }
}

/// Answers a server-trust challenge of one of `origins` that has a pin
/// whose certificate is in the server's chain by evaluating the chain with
/// that certificate as its only anchor. Every other challenge, and a chain
/// that fails, gets the system's default handling.
pub fn answer(
    origins: &AppOrigins,
    challenge: &NSURLAuthenticationChallenge,
    handler: &ChallengeHandler,
) {
    let Some(trust) = pinned_trust(origins, challenge) else {
        handler.call((
            NSURLSessionAuthChallengeDisposition::PerformDefaultHandling,
            ptr::null_mut(),
        ));
        return;
    };
    // SAFETY: credentialForTrust: takes a trust and returns a credential for it, iOS 3.
    let credential: Retained<NSURLCredential> =
        unsafe { msg_send![class!(NSURLCredential), credentialForTrust: &*trust] };
    handler.call((
        NSURLSessionAuthChallengeDisposition::UseCredential,
        Retained::as_ptr(&credential).cast_mut(),
    ));
}

/// The challenge's server trust, once it passed with its origin's pin.
fn pinned_trust(
    origins: &AppOrigins,
    challenge: &NSURLAuthenticationChallenge,
) -> Option<CFRetained<SecTrust>> {
    let space = challenge.protectionSpace();
    // SAFETY: Foundation exports the constant as an immutable NSString for the process's life.
    let server_trust = unsafe { NSURLAuthenticationMethodServerTrust };
    if *space.authenticationMethod() != *server_trust {
        return None;
    }
    let host = space.host().to_string();
    let origin = match space.port() {
        DEFAULT_PORT => format!("{HTTPS}{host}"),
        port => format!("{HTTPS}{host}:{port}"),
    };
    if !origins.contains(&origin) {
        return None;
    }
    let pin = NSUserDefaults::standardUserDefaults()
        .stringForKey(&pin_key(&origin))?
        .to_string();
    // objc2-foundation leaves out NSURLProtectionSpace's serverTrust, which needs Security.
    // SAFETY: serverTrust takes no arguments and returns the space's trust or NULL, iOS 3.
    let trust: *mut SecTrust = unsafe { msg_send![&space, serverTrust] };
    // SAFETY: the space owns the trust it returned, and retaining it keeps it alive here.
    let trust = unsafe { CFRetained::retain(NonNull::new(trust)?) };
    let anchor = chain(&trust)
        .into_iter()
        .find(|certificate| fingerprint(certificate) == pin)?;
    anchored_only(&trust, &anchor).then_some(trust)
}

fn pin_key(origin: &str) -> Retained<NSString> {
    NSString::from_str(&format!("{PIN_KEY_PREFIX}{origin}"))
}

/// The certificates the server sent, its own first.
fn chain(trust: &SecTrust) -> Vec<CFRetained<SecCertificate>> {
    // SAFETY: the trust is alive, and the array returned is a copy the caller owns.
    let Some(chain) = (unsafe { trust.certificate_chain() }) else {
        return Vec::new();
    };
    // SAFETY: SecTrustCopyCertificateChain returns an array of SecCertificate, iOS 15.
    let chain = unsafe { CFRetained::cast_unchecked::<CFArray<SecCertificate>>(chain) };
    chain.to_vec()
}

/// The certificate's SHA-256, as lowercase hexadecimal.
fn fingerprint(certificate: &SecCertificate) -> String {
    // SAFETY: the certificate is alive, and its DER bytes are a copy the caller owns.
    let der = unsafe { certificate.data() }.to_vec();
    let length = u32::try_from(der.len()).expect("a certificate is smaller than 4 GiB");
    let mut digest = [0; SHA256_LENGTH];
    // SAFETY: `der` holds `length` bytes and `digest` has room for a SHA-256.
    unsafe { CC_SHA256(der.as_ptr().cast(), length, digest.as_mut_ptr()) };
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Whether `trust` passes with `anchor` as the only certificate it trusts.
fn anchored_only(trust: &SecTrust, anchor: &SecCertificate) -> bool {
    let anchors = CFArray::from_objects(&[anchor]);
    // SAFETY: the trust is alive and `anchors` holds certificates.
    let anchored = unsafe { trust.set_anchor_certificates(Some(anchors.as_ref())) };
    // SAFETY: the trust is alive.
    let only = unsafe { trust.set_anchor_certificates_only(true) };
    // SAFETY: the trust is alive, and no error is asked for.
    anchored == errSecSuccess
        && only == errSecSuccess
        && unsafe { trust.evaluate_with_error(ptr::null_mut()) }
}
