use block2::RcBlock;
use hyperpane_core::{
    Error, ErrorKind,
    bridge::{self, CallId, NativeCall},
};
use objc2::{MainThreadMarker, runtime::Bool};
use objc2_foundation::{NSDictionary, NSURL};
use objc2_ui_kit::{UIApplication, UIApplicationOpenSettingsURLString};
use serde_json::json;

const CALLS_REMEDY: &str = "use the calls docs/capabilities.md lists under \"Settings\"";

/// Runs a `settings.*` call.
pub(crate) fn call(call: &NativeCall) {
    match call.name.as_str() {
        "settings.open" => open(call.id),
        _ => bridge::answer(call.id, Err(call.unknown(CALLS_REMEDY))),
    }
}

/// Opens the app's page in Settings, which sends the app to the background;
/// UIKit calls the completion on the main thread.
fn open(id: CallId) {
    let main_thread =
        MainThreadMarker::new().expect("WebKit calls the host's IPC handler on the main thread");
    // SAFETY: UIKit exports this constant, an immutable NSString, for the life of the process.
    let address = unsafe { UIApplicationOpenSettingsURLString };
    let Some(url) = NSURL::URLWithString(address) else {
        let error = Error::new(
            ErrorKind::Capability,
            format!("UIKit's Settings address {address} is not a URL"),
            "report this to hyperpane with the iOS version",
        );
        bridge::answer(id, Err(error));
        return;
    };
    let completion = RcBlock::new(move |opened: Bool| {
        bridge::answer(id, Ok(json!({ "opened": opened.as_bool() })));
    });
    // SAFETY: an empty dictionary is a valid set of open options.
    unsafe {
        UIApplication::sharedApplication(main_thread).openURL_options_completionHandler(
            &url,
            &NSDictionary::new(),
            Some(&completion),
        );
    }
}
