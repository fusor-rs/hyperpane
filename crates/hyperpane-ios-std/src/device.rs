use hyperpane_core::bridge::{self, NativeCall};
use objc2::MainThreadMarker;
use objc2_foundation::{NSBundle, NSLocale, NSString, NSTimeZone};
use objc2_ui_kit::{UIDevice, UIUserInterfaceIdiom};
use serde_json::{Value, json};

const CALLS_REMEDY: &str = "use the calls docs/capabilities.md lists under \"Device and app\"";

/// Runs a `device.*` call, which answers at once.
pub(crate) fn call(call: &NativeCall) {
    let result = match call.name.as_str() {
        "device.info" => Ok(info()),
        _ => Err(call.unknown(CALLS_REMEDY)),
    };
    bridge::answer(call.id, result);
}

fn info() -> Value {
    let main_thread =
        MainThreadMarker::new().expect("WebKit calls the host's IPC handler on the main thread");
    let device = UIDevice::currentDevice(main_thread);
    let bundle = NSBundle::mainBundle();
    // A key the bundle lacks, or holds as another type, reads as null.
    let info = |key: &str| {
        let value = bundle.objectForInfoDictionaryKey(&NSString::from_str(key))?;
        Some(value.downcast::<NSString>().ok()?.to_string())
    };
    let languages: Vec<_> = NSLocale::preferredLanguages()
        .iter()
        .map(|language| language.to_string())
        .collect();
    json!({
        "model": device.model().to_string(),
        "systemName": device.systemName().to_string(),
        "systemVersion": device.systemVersion().to_string(),
        "idiom": idiom(device.userInterfaceIdiom()),
        "simulator": cfg!(target_abi = "sim"),
        "appName": info("CFBundleDisplayName"),
        "appVersion": info("CFBundleShortVersionString"),
        "build": info("CFBundleVersion"),
        "bundleId": bundle.bundleIdentifier().map(|identifier| identifier.to_string()),
        "locale": NSLocale::currentLocale().localeIdentifier().to_string(),
        "languages": languages,
        "timeZone": NSTimeZone::localTimeZone().name().to_string(),
    })
}

/// An iPhone app also runs on iPads, Apple silicon Macs and Apple Vision Pro,
/// which report the iPad's idiom to it.
fn idiom(idiom: UIUserInterfaceIdiom) -> &'static str {
    match idiom {
        UIUserInterfaceIdiom::Phone => "phone",
        UIUserInterfaceIdiom::Pad => "pad",
        _ => "other",
    }
}
