use super::{arguments, unknown_call};
use crate::{
    Error, ErrorKind, WIDGET_DOCUMENT_KEY, app_group,
    bridge::{self, NativeCall},
};
use objc2::{AllocAnyThread, rc::Retained, runtime::AnyObject};
use objc2_foundation::{NSBundle, NSFileManager, NSString, NSUserDefaults};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::ffi::{CStr, c_char, c_void};

const CALLS_REMEDY: &str =
    "use the calls and arguments docs/capabilities.md lists under \"Widgets\"";
const BUNDLE_REMEDY: &str = "bundle the app with hyperpane, which links the widget's reload \
    function and the App Group entitlement into an app that declares ios.widget";
/// `RTLD_DEFAULT` in dlfcn.h: `((void *) -2)`, the handle that searches every
/// image in the process.
const RTLD_DEFAULT: *mut c_void = -2_isize as *mut c_void;
/// The function `Reload.swift` exports, which the CLI links into the host
/// only for apps that declare a widget.
const RELOAD: &CStr = c"hyperpane_widget_reload";

unsafe extern "C" {
    /// dlfcn.h's `void *dlsym(void *, const char *)`, declared with the type of
    /// the one function the host looks up: Apple's arm64 ABI returns a data
    /// pointer and a function pointer alike, and `Option` makes a null address
    /// `None`, as for any nullable C function pointer.
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> Option<extern "C" fn()>;
}

/// What the widget shows; `Widget.swift` decodes the same fields.
#[derive(Deserialize, Serialize)]
struct Document {
    title: String,
    body: String,
}

/// Runs a `widget.*` call, which answers through [`bridge::answer`].
pub(super) fn call(call: &NativeCall) {
    let result = match call.name.as_str() {
        "widget.update" => arguments(call, CALLS_REMEDY).and_then(|document| update(&document)),
        "widget.clear" => clear(),
        _ => Err(unknown_call(call, CALLS_REMEDY)),
    };
    bridge::answer(call.id, result.map(|()| Value::Null));
}

/// Stores `document` where the widget reads it and has WidgetKit reload it.
fn update(document: &Document) -> Result<(), Error> {
    let json = serde_json::to_string(document).expect("a document of strings serializes");
    let json = NSString::from_str(&json);
    let value: &AnyObject = &json;
    let defaults = group_defaults()?;
    // SAFETY: an NSString is a property-list object, which NSUserDefaults stores.
    unsafe { defaults.setObject_forKey(Some(value), &NSString::from_str(WIDGET_DOCUMENT_KEY)) };
    reload()
}

fn clear() -> Result<(), Error> {
    group_defaults()?.removeObjectForKey(&NSString::from_str(WIDGET_DOCUMENT_KEY));
    reload()
}

/// The defaults of the App Group that the app shares with its widget.
fn group_defaults() -> Result<Retained<NSUserDefaults>, Error> {
    let bundle_id = NSBundle::mainBundle().bundleIdentifier().ok_or_else(|| {
        Error::new(
            ErrorKind::Capability,
            "the app has no bundle identifier",
            BUNDLE_REMEDY,
        )
    })?;
    let group = NSString::from_str(&app_group(&bundle_id.to_string()));
    let unavailable = || {
        Error::new(
            ErrorKind::Capability,
            format!("the app cannot use the App Group {group}"),
            BUNDLE_REMEDY,
        )
    };
    // Without the entitlement there is no group container, and the group's
    // defaults are the app's own, which the widget cannot read.
    NSFileManager::defaultManager()
        .containerURLForSecurityApplicationGroupIdentifier(&group)
        .ok_or_else(unavailable)?;
    NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&group)).ok_or_else(unavailable)
}

/// Has WidgetKit reload the widget, through the Swift function the CLI links
/// in, since WidgetKit has no Objective-C interface.
fn reload() -> Result<(), Error> {
    // SAFETY: dlsym takes RTLD_DEFAULT and a NUL-terminated name. The symbol,
    // when found, is Reload.swift's @_cdecl function, which takes no arguments
    // and returns nothing, as `dlsym` is declared here to return.
    let reload = unsafe { dlsym(RTLD_DEFAULT, RELOAD.as_ptr()) };
    let reload = reload.ok_or_else(|| {
        Error::new(
            ErrorKind::Capability,
            "the app was linked without the widget's reload function",
            BUNDLE_REMEDY,
        )
    })?;
    reload();
    Ok(())
}
