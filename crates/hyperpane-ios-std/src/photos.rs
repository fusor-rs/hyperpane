use crate::{
    file::{PickedFile, mime_type},
    presenter,
};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use hyperpane_core::{
    Error, ErrorKind,
    bridge::{self, CallId, NativeCall},
};
use objc2::{
    MainThreadMarker, MainThreadOnly, define_class, extern_class, extern_methods, msg_send,
    rc::{Allocated, Retained},
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{NSArray, NSData, NSError, NSInteger, NSItemProvider};
use objc2_photos_ui::{
    PHPickerConfiguration, PHPickerConfigurationAssetRepresentationMode, PHPickerFilter,
    PHPickerResult, PHPickerViewControllerDelegate,
};
use objc2_ui_kit::{UIResponder, UIViewController};
use objc2_uniform_type_identifiers::UTType;
use serde::Deserialize;
use serde_json::json;
use std::{cell::RefCell, collections::VecDeque};

const CALLS_REMEDY: &str =
    "use the calls and arguments docs/capabilities.md lists under \"Photos\"";

#[derive(Deserialize)]
#[serde(default)]
struct Selection {
    /// How many images the person may pick; 0 for any number.
    limit: u8,
}

impl Default for Selection {
    fn default() -> Self {
        Self { limit: 1 }
    }
}

extern_class!(
    /// PhotosUI's photo picker, a UIViewController on iOS (PHPicker.h).
    /// objc2-photos-ui 0.3.2 declares it for macOS only.
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "PHPickerViewController"]
    struct PickerController;
);

impl PickerController {
    extern_methods!(
        /// PHPicker.h: `- initWithConfiguration:(PHPickerConfiguration *)configuration`.
        #[unsafe(method(initWithConfiguration:))]
        #[unsafe(method_family = init)]
        fn init_with_configuration(
            this: Allocated<Self>,
            configuration: &PHPickerConfiguration,
        ) -> Retained<Self>;

        /// PHPicker.h: `@property (weak) id<PHPickerViewControllerDelegate> delegate`.
        #[unsafe(method(setDelegate:))]
        #[unsafe(method_family = none)]
        fn set_delegate(
            &self,
            delegate: Option<&ProtocolObject<dyn PHPickerViewControllerDelegate>>,
        );
    );
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HyperpanePhotoPickerDelegate"]
    struct PickerDelegate;

    unsafe impl NSObjectProtocol for PickerDelegate {}

    unsafe impl PHPickerViewControllerDelegate for PickerDelegate {
        /// PhotosUI calls it for Cancel too, with no results.
        #[unsafe(method(picker:didFinishPicking:))]
        fn did_finish_picking(&self, picker: &UIViewController, results: &NSArray<PHPickerResult>) {
            picker.dismissViewControllerAnimated_completion(true, None);
            picked(results);
        }
    }
);

/// A `photos.pick` call, from the picker's presentation until its images
/// have loaded.
struct Picking {
    id: CallId,
    /// The picked images still to load, one at a time.
    pending: VecDeque<Retained<NSItemProvider>>,
    files: Vec<PickedFile>,
}

thread_local! {
    /// Made once and never released: the picker holds its delegate weakly,
    /// and releasing it from its own callback would free it mid-call.
    static DELEGATE: RefCell<Option<Retained<PickerDelegate>>> = const { RefCell::new(None) };
    static PICKING: RefCell<Option<Picking>> = const { RefCell::new(None) };
}

/// Runs a `photos.*` call; `photos.pick` answers once the person is done and
/// the images have loaded.
pub(crate) fn call(call: &NativeCall) {
    let shown = match call.name.as_str() {
        "photos.pick" => call
            .arguments(CALLS_REMEDY)
            .and_then(|selection: Selection| pick(call.id, selection.limit)),
        _ => Err(call.unknown(CALLS_REMEDY)),
    };
    if let Err(error) = shown {
        bridge::answer(call.id, Err(error));
    }
}

fn pick(id: CallId, limit: u8) -> Result<(), Error> {
    if PICKING.with_borrow(Option::is_some) {
        return Err(Error::new(
            ErrorKind::Capability,
            "photos.pick is already showing the photo picker",
            "wait for the first photos.pick to answer",
        ));
    }
    let main_thread =
        MainThreadMarker::new().expect("WebKit calls the host's IPC handler on the main thread");
    let presenter = presenter(main_thread)?;
    let picker = PickerController::init_with_configuration(
        PickerController::alloc(main_thread),
        &configuration(limit),
    );
    let delegate = DELEGATE.with_borrow_mut(|delegate| {
        let delegate = delegate.get_or_insert_with(|| {
            // SAFETY: PickerDelegate adds no instance variables to NSObject,
            // so NSObject's init initializes it.
            unsafe { msg_send![PickerDelegate::alloc(main_thread), init] }
        });
        delegate.clone()
    });
    picker.set_delegate(Some(ProtocolObject::from_ref(&*delegate)));
    PICKING.set(Some(Picking {
        id,
        pending: VecDeque::new(),
        files: Vec::new(),
    }));
    presenter.presentViewController_animated_completion(&picker, true, None);
    Ok(())
}

/// Images only; HEIC photos arrive transcoded to JPEG, which every browser
/// engine decodes.
fn configuration(limit: u8) -> Retained<PHPickerConfiguration> {
    // SAFETY: a new configuration has no state to share.
    let configuration = unsafe { PHPickerConfiguration::new() };
    // SAFETY: the configuration is not shared yet.
    unsafe { configuration.setSelectionLimit(NSInteger::from(limit)) };
    // SAFETY: the images filter is a shared, immutable PHPickerFilter.
    let images = unsafe { PHPickerFilter::imagesFilter() };
    // SAFETY: the configuration is not shared yet.
    unsafe { configuration.setFilter(Some(&images)) };
    let compatible = PHPickerConfigurationAssetRepresentationMode::Compatible;
    // SAFETY: the configuration is not shared yet.
    unsafe { configuration.setPreferredAssetRepresentationMode(compatible) };
    configuration
}

fn picked(results: &NSArray<PHPickerResult>) {
    let providers = results
        .iter()
        // SAFETY: a picker result holds the item provider of the picked image.
        .map(|result| unsafe { result.itemProvider() })
        .collect();
    PICKING.with_borrow_mut(|picking| {
        if let Some(picking) = picking {
            picking.pending = providers;
        }
    });
    load_next();
}

/// Loads the next picked image in its first registered type, the one
/// PhotosUI prefers; once none is left, answers with every image.
fn load_next() {
    let next = PICKING.with_borrow_mut(|picking| picking.as_mut()?.pending.pop_front());
    let Some(provider) = next else {
        if let Some(picking) = PICKING.take() {
            bridge::answer(picking.id, Ok(json!({ "files": picking.files })));
        }
        return;
    };
    let Some(type_identifier) = provider.registeredTypeIdentifiers().firstObject() else {
        loaded(Err(unloadable("PhotosUI offered no type for it")));
        return;
    };
    let name = provider.suggestedName().map(|name| name.to_string());
    let content_type = UTType::typeWithIdentifier(&type_identifier);
    let mime_type = content_type.as_deref().and_then(mime_type);
    let completion = RcBlock::new(move |data: *mut NSData, error: *mut NSError| {
        // SAFETY: NSItemProvider passes nil or data that lives while the handler runs.
        let data = unsafe { data.as_ref() };
        // SAFETY: NSItemProvider passes nil or an error that lives while the handler runs.
        let error = unsafe { error.as_ref() };
        let file = data
            .map(|data| PickedFile::new(name.clone(), mime_type.clone(), data))
            .ok_or_else(|| {
                let detail = error.map(|error| error.localizedDescription().to_string());
                unloadable(&detail.unwrap_or_else(|| "PhotosUI gave no data".into()))
            });
        DispatchQueue::main().exec_async(move || loaded(file));
    });
    // SAFETY: the completion captures only strings and hands its result to the main thread.
    unsafe {
        provider.loadDataRepresentationForTypeIdentifier_completionHandler(
            &type_identifier,
            &completion,
        );
    }
}

fn loaded(file: Result<PickedFile, Error>) {
    match file {
        Ok(file) => {
            PICKING.with_borrow_mut(|picking| {
                if let Some(picking) = picking {
                    picking.files.push(file);
                }
            });
            load_next();
        }
        Err(error) => {
            if let Some(picking) = PICKING.take() {
                bridge::answer(picking.id, Err(error));
            }
        }
    }
}

fn unloadable(detail: &str) -> Error {
    Error::new(
        ErrorKind::Capability,
        format!("photos.pick cannot load a picked image: {detail}"),
        "pick the image again; an image only in iCloud needs a network connection",
    )
}
