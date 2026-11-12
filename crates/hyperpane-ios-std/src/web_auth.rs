use crate::{key_window, no_window};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use hyperpane_core::{
    Error, ErrorKind,
    bridge::{self, CallId, NativeCall},
};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_authentication_services::{
    ASWebAuthenticationPresentationContextProviding, ASWebAuthenticationSession,
    ASWebAuthenticationSessionErrorCode, ASWebAuthenticationSessionErrorDomain,
};
use objc2_foundation::{NSError, NSString, NSURL};
use objc2_ui_kit::UIWindow;
use serde::Deserialize;
use serde_json::{Value, json};
use std::cell::RefCell;

const CALLS_REMEDY: &str =
    "use the calls and arguments docs/capabilities.md lists under \"Web authentication\"";
const HTTPS: &str = "https://";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Start {
    url: String,
    callback_scheme: String,
}

define_class!(
    /// Shows the sign-in sheet over the window that was key when the page
    /// called.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Retained<UIWindow>]
    #[name = "HyperpaneWebAuthAnchor"]
    struct Anchor;

    unsafe impl NSObjectProtocol for Anchor {}

    unsafe impl ASWebAuthenticationPresentationContextProviding for Anchor {
        /// objc2-authentication-services 0.3.2 declares this method for macOS
        /// only; on iOS, ASWebAuthenticationSession.h returns a UIWindow.
        #[unsafe(method_id(presentationAnchorForWebAuthenticationSession:))]
        fn presentation_anchor(&self, _session: &ASWebAuthenticationSession) -> Retained<UIWindow> {
            self.ivars().clone()
        }
    }
);

/// The `webAuth.start` call whose session runs.
struct Signing {
    id: CallId,
    /// The app keeps the session alive until it completes.
    _session: Retained<ASWebAuthenticationSession>,
    /// The session holds its presentation context provider weakly.
    _anchor: Retained<Anchor>,
}

thread_local! {
    static SIGNING: RefCell<Option<Signing>> = const { RefCell::new(None) };
}

/// Runs a `webAuth.*` call; `webAuth.start` answers once the session
/// completes.
pub(crate) fn call(call: &NativeCall) {
    let started = match call.name.as_str() {
        "webAuth.start" => call
            .arguments(CALLS_REMEDY)
            .and_then(|start| self::start(call.id, &start)),
        _ => Err(call.unknown(CALLS_REMEDY)),
    };
    if let Err(error) = started {
        bridge::answer(call.id, Err(error));
    }
}

fn start(id: CallId, start: &Start) -> Result<(), Error> {
    let invalid = |message: &str| Error::new(ErrorKind::Capability, message, CALLS_REMEDY);
    if SIGNING.with_borrow(Option::is_some) {
        return Err(Error::new(
            ErrorKind::Capability,
            "webAuth.start is already showing a sign-in",
            "wait for the first webAuth.start to answer",
        ));
    }
    let url = Some(start.url.as_str())
        .filter(|url| url.starts_with(HTTPS))
        .and_then(|url| NSURL::URLWithString(&NSString::from_str(url)))
        .ok_or_else(|| invalid("webAuth.start needs a url that is an https URL"))?;
    let main_thread =
        MainThreadMarker::new().expect("WebKit calls the host's IPC handler on the main thread");
    let window = key_window(main_thread).ok_or_else(no_window)?;
    let anchor = Anchor::alloc(main_thread).set_ivars(window);
    // SAFETY: Anchor's instance variables are set, and NSObject's init initializes the rest.
    let anchor: Retained<Anchor> = unsafe { msg_send![super(anchor), init] };
    let completion = RcBlock::new(move |callback: *mut NSURL, error: *mut NSError| {
        // SAFETY: AuthenticationServices passes nil or a URL that lives while the handler runs.
        let callback = unsafe { callback.as_ref() };
        // SAFETY: AuthenticationServices passes nil or an error that lives while the handler runs.
        let error = unsafe { error.as_ref() };
        let outcome = outcome(callback, error);
        DispatchQueue::main().exec_async(move || finished(id, outcome));
    });
    #[expect(
        deprecated,
        reason = "initWithURL:callback:completionHandler: needs iOS 17.4; the app supports 17.0"
    )]
    // SAFETY: the session copies the handler, which captures only the call's identifier.
    let session = unsafe {
        ASWebAuthenticationSession::initWithURL_callbackURLScheme_completionHandler(
            ASWebAuthenticationSession::alloc(),
            &url,
            Some(&NSString::from_str(&start.callback_scheme)),
            RcBlock::as_ptr(&completion),
        )
    };
    // SAFETY: the provider is kept alive in SIGNING for as long as the session.
    unsafe { session.setPresentationContextProvider(Some(ProtocolObject::from_ref(&*anchor))) };
    // Not ephemeral: the sheet shares Safari's cookies, passkeys and trust settings.
    // SAFETY: the session has not started.
    unsafe { session.setPrefersEphemeralWebBrowserSession(false) };
    SIGNING.set(Some(Signing {
        id,
        _session: session.clone(),
        _anchor: anchor,
    }));
    // SAFETY: the session is new, so this is its only start.
    if !unsafe { session.start() } {
        finished(id, Err(invalid("iOS cannot start the sign-in session")));
    }
    Ok(())
}

/// The callback URL, or why there is none.
fn outcome(callback: Option<&NSURL>, error: Option<&NSError>) -> Result<Value, Error> {
    if let Some(url) = callback.and_then(NSURL::absoluteString) {
        return Ok(json!({ "url": url.to_string() }));
    }
    let Some(error) = error else {
        return Err(Error::new(
            ErrorKind::Capability,
            "webAuth.start ended with neither a callback URL nor an error",
            CALLS_REMEDY,
        ));
    };
    // SAFETY: the error domain is an immutable NSString that AuthenticationServices exports.
    let domain = unsafe { ASWebAuthenticationSessionErrorDomain };
    let cancelled = ASWebAuthenticationSessionErrorCode(error.code())
        == ASWebAuthenticationSessionErrorCode::CanceledLogin;
    if *error.domain() == *domain && cancelled {
        return Err(Error::new(
            ErrorKind::Cancelled,
            "the person cancelled the sign-in",
            "call webAuth.start again when the person wants to sign in",
        ));
    }
    Err(Error::new(
        ErrorKind::Capability,
        format!("webAuth.start failed: {}", error.localizedDescription()),
        CALLS_REMEDY,
    ))
}

/// Answers call `id` once: the session completes once, and a session that
/// cannot start may also complete with an error.
fn finished(id: CallId, outcome: Result<Value, Error>) {
    let current =
        SIGNING.with_borrow(|signing| signing.as_ref().is_some_and(|running| running.id == id));
    if current {
        SIGNING.set(None);
        bridge::answer(id, outcome);
    }
}
