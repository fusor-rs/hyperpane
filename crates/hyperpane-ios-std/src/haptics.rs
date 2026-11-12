use hyperpane_core::bridge::{self, NativeCall};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{
    UIImpactFeedbackGenerator, UIImpactFeedbackStyle, UINotificationFeedbackGenerator,
    UINotificationFeedbackType, UISelectionFeedbackGenerator,
};
use serde::Deserialize;
use serde_json::Value;

const CALLS_REMEDY: &str =
    "use the calls and arguments docs/capabilities.md lists under \"Haptics\"";

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Impact {
    Light,
    #[default]
    Medium,
    Heavy,
    Soft,
    Rigid,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ImpactArguments {
    style: Impact,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Notification {
    Success,
    Warning,
    Error,
}

#[derive(Deserialize)]
struct NotificationArguments {
    #[serde(rename = "type")]
    kind: Notification,
}

/// Runs a `haptics.*` call, which answers at once; devices without a Taptic
/// Engine, and the simulator, feel nothing.
pub(crate) fn call(call: &NativeCall) {
    let main_thread =
        MainThreadMarker::new().expect("WebKit calls the host's IPC handler on the main thread");
    let result = match call.name.as_str() {
        "haptics.impact" => call
            .arguments(CALLS_REMEDY)
            .map(|arguments: ImpactArguments| impact(&arguments.style, main_thread)),
        "haptics.notification" => call
            .arguments(CALLS_REMEDY)
            .map(|arguments: NotificationArguments| notification(&arguments.kind, main_thread)),
        "haptics.selection" => {
            UISelectionFeedbackGenerator::new(main_thread).selectionChanged();
            Ok(())
        }
        _ => Err(call.unknown(CALLS_REMEDY)),
    };
    bridge::answer(call.id, result.map(|()| Value::Null));
}

#[expect(
    deprecated,
    reason = "UIImpactFeedbackGenerator.h marks initWithStyle: API_TO_BE_DEPRECATED; its \
        replacement needs iOS 17.5, and the host supports iOS 17.0"
)]
fn impact(style: &Impact, main_thread: MainThreadMarker) {
    let style = match style {
        Impact::Light => UIImpactFeedbackStyle::Light,
        Impact::Medium => UIImpactFeedbackStyle::Medium,
        Impact::Heavy => UIImpactFeedbackStyle::Heavy,
        Impact::Soft => UIImpactFeedbackStyle::Soft,
        Impact::Rigid => UIImpactFeedbackStyle::Rigid,
    };
    UIImpactFeedbackGenerator::initWithStyle(UIImpactFeedbackGenerator::alloc(main_thread), style)
        .impactOccurred();
}

fn notification(kind: &Notification, main_thread: MainThreadMarker) {
    let kind = match kind {
        Notification::Success => UINotificationFeedbackType::Success,
        Notification::Warning => UINotificationFeedbackType::Warning,
        Notification::Error => UINotificationFeedbackType::Error,
    };
    UINotificationFeedbackGenerator::new(main_thread).notificationOccurred(kind);
}
