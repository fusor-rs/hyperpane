use hyperpane_core::{Error, ErrorKind, HostEvent, emit};
use objc2::{
    ClassType, MainThreadOnly, define_class,
    rc::Retained,
    runtime::{AnyClass, NSObject},
    sel,
};
use objc2_ui_kit::UIView;
use std::ffi::CStr;

/// WebKit's private view that holds the page and becomes first responder for
/// its fields. Its own `inputAccessoryView` returns the form accessory bar.
const CONTENT_VIEW: &CStr = c"WKContentView";

// Never instantiated: it lends WKContentView an implementation whose
// signature objc2 checked.
define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HyperpaneNoFormAccessory"]
    struct NoFormAccessory;

    impl NoFormAccessory {
        #[unsafe(method_id(inputAccessoryView))]
        fn input_accessory_view(&self) -> Option<Retained<UIView>> {
            None
        }
    }
);

/// Removes the bar with the previous, next and Done buttons that WebKit puts
/// above the keyboard when a field of the page has focus, in every web view
/// of the app. The keyboard itself, with its predictions, dictation and the
/// edit menu, is not an accessory and stays.
pub(crate) fn hide_form_accessory() {
    let selector = sel!(inputAccessoryView);
    // Only WKContentView's own method: replacing an inherited one would change
    // UIResponder for every view of the app.
    let own = AnyClass::get(CONTENT_VIEW).and_then(|content_view| {
        let methods = content_view.instance_methods();
        methods
            .iter()
            .copied()
            .find(|method| method.name() == selector)
    });
    let Some(accessory) = own else {
        emit(&HostEvent::Error(Error::new(
            ErrorKind::WebView,
            "WebKit's WKContentView has no inputAccessoryView of its own, so the form \
                accessory bar still shows above the keyboard",
            "report this iOS version to hyperpane",
        )));
        return;
    };
    let none = NoFormAccessory::class()
        .instance_method(selector)
        .expect("NoFormAccessory defines inputAccessoryView")
        .implementation();
    // SAFETY: both take no arguments and return a UIView or nil, and WebKit
    // returns nil itself whenever a focused element needs no bar.
    unsafe { accessory.set_implementation(none) };
}
