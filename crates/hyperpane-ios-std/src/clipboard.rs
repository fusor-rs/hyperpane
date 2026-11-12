use hyperpane_core::bridge::{self, NativeCall};
use objc2_foundation::NSString;
use objc2_ui_kit::UIPasteboard;
use serde::Deserialize;
use serde_json::{Value, json};

const CALLS_REMEDY: &str =
    "use the calls and arguments docs/capabilities.md lists under \"Clipboard\"";

#[derive(Deserialize)]
struct Text {
    text: String,
}

/// Runs a `clipboard.*` call, which answers at once.
pub(crate) fn call(call: &NativeCall) {
    let pasteboard = UIPasteboard::generalPasteboard();
    let result = match call.name.as_str() {
        "clipboard.read" => {
            // SAFETY: the bridge runs calls on the main thread, where UIKit's pasteboard is used.
            let text = unsafe { pasteboard.string() };
            Ok(json!({ "text": text.map(|text| text.to_string()) }))
        }
        "clipboard.write" => call.arguments(CALLS_REMEDY).map(|Text { text }| {
            // SAFETY: the bridge runs calls on the main thread, where UIKit's pasteboard is used.
            unsafe { pasteboard.setString(Some(&NSString::from_str(&text))) };
            Value::Null
        }),
        _ => Err(call.unknown(CALLS_REMEDY)),
    };
    bridge::answer(call.id, result);
}
