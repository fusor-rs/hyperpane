use crate::{answer_on_main, presenter};
use block2::RcBlock;
use hyperpane_core::{
    Error, ErrorKind,
    bridge::{self, CallId, NativeCall},
};
use objc2::{
    MainThreadMarker, MainThreadOnly,
    rc::Retained,
    runtime::{AnyObject, Bool},
};
use objc2_core_foundation::{CGRect, CGSize};
use objc2_foundation::{NSArray, NSError, NSString, NSURL};
use objc2_ui_kit::{UIActivityType, UIActivityViewController, UIPopoverArrowDirection};
use serde::Deserialize;
use serde_json::json;

const CALLS_REMEDY: &str = "use the calls and arguments docs/capabilities.md lists under \"Share\"";

#[derive(Deserialize)]
struct Content {
    text: Option<String>,
    url: Option<String>,
}

/// Runs a `share.*` call; `share.show` answers once the person closes the
/// sheet.
pub(crate) fn call(call: &NativeCall) {
    let shown = match call.name.as_str() {
        "share.show" => call
            .arguments(CALLS_REMEDY)
            .and_then(|content| show(call.id, &content)),
        _ => Err(call.unknown(CALLS_REMEDY)),
    };
    if let Err(error) = shown {
        bridge::answer(call.id, Err(error));
    }
}

fn show(id: CallId, content: &Content) -> Result<(), Error> {
    let items = items(content)?;
    let main_thread =
        MainThreadMarker::new().expect("WebKit calls the host's IPC handler on the main thread");
    let presenter = presenter(main_thread)?;
    // SAFETY: the items are an NSString and an NSURL, which the share sheet takes.
    let sheet = unsafe {
        UIActivityViewController::initWithActivityItems_applicationActivities(
            UIActivityViewController::alloc(main_thread),
            &NSArray::from_retained_slice(&items),
            None,
        )
    };
    let closed = RcBlock::new(
        move |activity: *mut UIActivityType,
              completed: Bool,
              _items: *mut NSArray,
              _error: *mut NSError| {
            // SAFETY: UIKit passes nil or an activity type that lives while the handler runs.
            let activity = unsafe { activity.as_ref() }.map(|activity| activity.to_string());
            let outcome = json!({ "completed": completed.as_bool(), "activity": activity });
            answer_on_main(id, Ok(outcome));
        },
    );
    // SAFETY: the sheet copies the handler, which captures only the call's identifier.
    unsafe { sheet.setCompletionWithItemsHandler(RcBlock::as_ptr(&closed)) };
    // On an iPad the sheet is a popover, which needs a place to point at.
    if let (Some(popover), Some(view)) = (sheet.popoverPresentationController(), presenter.view()) {
        popover.setSourceView(Some(&view));
        popover.setSourceRect(CGRect::new(view.bounds().mid(), CGSize::ZERO));
        popover.setPermittedArrowDirections(UIPopoverArrowDirection::empty());
    }
    presenter.presentViewController_animated_completion(&sheet, true, None);
    Ok(())
}

/// The text and the URL the sheet shares, at least one of them.
fn items(content: &Content) -> Result<Vec<Retained<AnyObject>>, Error> {
    let invalid = |message: &str| Error::new(ErrorKind::Capability, message, CALLS_REMEDY);
    let mut items: Vec<Retained<AnyObject>> = Vec::new();
    if let Some(text) = &content.text {
        items.push(NSString::from_str(text).into());
    }
    if let Some(url) = &content.url {
        let url = NSURL::URLWithString(&NSString::from_str(url))
            .ok_or_else(|| invalid("share.show has a url that is not a URL"))?;
        items.push(url.into());
    }
    if items.is_empty() {
        return Err(invalid("share.show needs text, a url, or both"));
    }
    Ok(items)
}
