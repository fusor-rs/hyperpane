use crate::{
    file::{PickedFile, mime_type},
    presenter,
};
use hyperpane_core::{
    Error, ErrorKind,
    bridge::{self, CallId, NativeCall},
};
use objc2::{
    MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{NSArray, NSData, NSString, NSURL};
use objc2_ui_kit::{UIDocumentPickerDelegate, UIDocumentPickerViewController};
use objc2_uniform_type_identifiers::UTType;
use serde::Deserialize;
use serde_json::json;
use std::{cell::RefCell, fs};

const CALLS_REMEDY: &str = "use the calls and arguments docs/capabilities.md lists under \"Files\"";
/// Any file.
const ITEM_TYPE: &str = "public.item";

#[derive(Deserialize)]
#[serde(default)]
struct Selection {
    /// Uniform Type Identifiers of the files the person may pick.
    types: Vec<String>,
    multiple: bool,
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            types: vec![ITEM_TYPE.to_owned()],
            multiple: false,
        }
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HyperpaneDocumentPickerDelegate"]
    struct PickerDelegate;

    unsafe impl NSObjectProtocol for PickerDelegate {}

    unsafe impl UIDocumentPickerDelegate for PickerDelegate {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn did_pick(&self, _picker: &UIDocumentPickerViewController, urls: &NSArray<NSURL>) {
            let files = urls.iter().map(|url| read(&url)).collect();
            finish(files);
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn was_cancelled(&self, _picker: &UIDocumentPickerViewController) {
            finish(Ok(Vec::new()));
        }
    }
);

thread_local! {
    /// Made once and never released: the picker holds its delegate weakly,
    /// and releasing it from its own callback would free it mid-call.
    static DELEGATE: RefCell<Option<Retained<PickerDelegate>>> = const { RefCell::new(None) };
    /// The waiting `files.pick` call.
    static PICKING: RefCell<Option<CallId>> = const { RefCell::new(None) };
}

/// Runs a `files.*` call; `files.pick` answers once the person is done.
pub(crate) fn call(call: &NativeCall) {
    let shown = match call.name.as_str() {
        "files.pick" => call
            .arguments(CALLS_REMEDY)
            .and_then(|selection| pick(call.id, &selection)),
        _ => Err(call.unknown(CALLS_REMEDY)),
    };
    if let Err(error) = shown {
        bridge::answer(call.id, Err(error));
    }
}

/// The picker copies the picked files into the app's temporary directory,
/// which needs no access to the originals.
fn pick(id: CallId, selection: &Selection) -> Result<(), Error> {
    if PICKING.with_borrow(Option::is_some) {
        return Err(Error::new(
            ErrorKind::Capability,
            "files.pick is already showing the document picker",
            "wait for the first files.pick to answer",
        ));
    }
    let types = selection
        .types
        .iter()
        .map(|identifier| {
            UTType::typeWithIdentifier(&NSString::from_str(identifier)).ok_or_else(|| {
                Error::new(
                    ErrorKind::Capability,
                    format!("files.pick has the unknown type {identifier:?}"),
                    "use Uniform Type Identifiers, such as public.item, public.image or \
                        com.adobe.pdf",
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let main_thread =
        MainThreadMarker::new().expect("WebKit calls the host's IPC handler on the main thread");
    let presenter = presenter(main_thread)?;
    let picker = UIDocumentPickerViewController::initForOpeningContentTypes_asCopy(
        UIDocumentPickerViewController::alloc(main_thread),
        &NSArray::from_retained_slice(&types),
        true,
    );
    picker.setAllowsMultipleSelection(selection.multiple);
    let delegate = DELEGATE.with_borrow_mut(|delegate| {
        let delegate = delegate.get_or_insert_with(|| {
            // SAFETY: PickerDelegate adds no instance variables to NSObject,
            // so NSObject's init initializes it.
            unsafe { msg_send![PickerDelegate::alloc(main_thread), init] }
        });
        delegate.clone()
    });
    picker.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    PICKING.set(Some(id));
    presenter.presentViewController_animated_completion(&picker, true, None);
    Ok(())
}

fn finish(files: Result<Vec<PickedFile>, Error>) {
    if let Some(id) = PICKING.take() {
        bridge::answer(id, files.map(|files| json!({ "files": files })));
    }
}

fn read(url: &NSURL) -> Result<PickedFile, Error> {
    let unreadable = |detail: String| {
        Error::new(
            ErrorKind::Capability,
            format!("files.pick cannot read a picked file: {detail}"),
            "pick the file again",
        )
    };
    let path = url
        .path()
        .ok_or_else(|| unreadable(format!("{url:?} is not a file URL")))?;
    let bytes =
        fs::read(path.to_string()).map_err(|error| unreadable(format!("{path}: {error}")))?;
    let content_type = url
        .pathExtension()
        .and_then(|extension| UTType::typeWithFilenameExtension(&extension));
    Ok(PickedFile::new(
        url.lastPathComponent().map(|name| name.to_string()),
        content_type.as_deref().and_then(mime_type),
        &NSData::with_bytes(&bytes),
    ))
}
