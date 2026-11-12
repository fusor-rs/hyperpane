use hyperpane_core::{
    Error, ErrorKind,
    bridge::{self, CallId, NativeCall},
};
use objc2::{
    MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_core_location::{
    CLAuthorizationStatus, CLLocation, CLLocationManager, CLLocationManagerDelegate,
};
use objc2_foundation::{NSArray, NSError};
use serde_json::{Value, json};
use std::{cell::RefCell, mem};

const CALLS_REMEDY: &str = "use the calls docs/capabilities.md lists under \"Location\"";
const MILLISECONDS_PER_SECOND: f64 = 1000.0;

/// The location manager and the calls that wait for it.
struct Locator {
    manager: Retained<CLLocationManager>,
    /// Kept alive here: the manager holds its delegate weakly.
    _delegate: Retained<LocationDelegate>,
    /// `location.requestPermission` calls that wait for the person's answer.
    asking: Vec<CallId>,
    /// `location.current` calls that wait for a position.
    locating: Vec<CallId>,
}

thread_local! {
    /// Made on the first call. CoreLocation calls the delegate on the thread
    /// that made the manager, the main thread.
    static LOCATOR: RefCell<Option<Locator>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HyperpaneLocationDelegate"]
    struct LocationDelegate;

    unsafe impl NSObjectProtocol for LocationDelegate {}

    unsafe impl CLLocationManagerDelegate for LocationDelegate {
        #[unsafe(method(locationManagerDidChangeAuthorization:))]
        fn did_change_authorization(&self, manager: &CLLocationManager) {
            authorization_changed(manager);
        }

        #[unsafe(method(locationManager:didUpdateLocations:))]
        fn did_update_locations(
            &self,
            _manager: &CLLocationManager,
            locations: &NSArray<CLLocation>,
        ) {
            if let Some(location) = locations.lastObject() {
                located(&Ok(position(&location)));
            }
        }

        #[unsafe(method(locationManager:didFailWithError:))]
        fn did_fail(&self, _manager: &CLLocationManager, error: &NSError) {
            located(&Err(Error::new(
                ErrorKind::Capability,
                format!("location.current failed: {}", error.localizedDescription()),
                "check that Location Services are on; in the simulator, set a location with \
                    `xcrun simctl location booted set <latitude>,<longitude>`",
            )));
        }
    }
);

impl Locator {
    fn new() -> Self {
        let main_thread = MainThreadMarker::new()
            .expect("WebKit calls the host's IPC handler on the main thread");
        // SAFETY: LocationDelegate adds no instance variables to NSObject, so
        // NSObject's init initializes it.
        let delegate: Retained<LocationDelegate> =
            unsafe { msg_send![LocationDelegate::alloc(main_thread), init] };
        // SAFETY: made on the main thread, the manager calls its delegate there.
        let manager = unsafe { CLLocationManager::new() };
        // SAFETY: the locator keeps the delegate alive as long as the manager.
        unsafe { manager.setDelegate(Some(ProtocolObject::from_ref(&*delegate))) };
        Self {
            manager,
            _delegate: delegate,
            asking: Vec::new(),
            locating: Vec::new(),
        }
    }
}

/// Runs a `location.*` call, which answers once iOS does.
pub(crate) fn call(call: &NativeCall) {
    match call.name.as_str() {
        "location.requestPermission" => request_permission(call.id),
        "location.current" => current(call.id),
        _ => bridge::answer(call.id, Err(call.unknown(CALLS_REMEDY))),
    }
}

/// The manager, made outside the locator's borrow, since CoreLocation may
/// call the delegate as soon as it has one.
fn manager() -> Retained<CLLocationManager> {
    if let Some(manager) = LOCATOR.with_borrow(|locator| Some(locator.as_ref()?.manager.clone())) {
        return manager;
    }
    let locator = Locator::new();
    let manager = locator.manager.clone();
    LOCATOR.set(Some(locator));
    manager
}

fn status(manager: &CLLocationManager) -> CLAuthorizationStatus {
    // SAFETY: the manager answers on the main thread, where it was made.
    unsafe { manager.authorizationStatus() }
}

fn granted(status: CLAuthorizationStatus) -> bool {
    status == CLAuthorizationStatus::AuthorizedWhenInUse
        || status == CLAuthorizationStatus::AuthorizedAlways
}

fn request_permission(id: CallId) {
    let manager = manager();
    let status = status(&manager);
    if status != CLAuthorizationStatus::NotDetermined {
        bridge::answer(id, Ok(json!({ "granted": granted(status) })));
        return;
    }
    LOCATOR.with_borrow_mut(|locator| locator.as_mut().map(|locator| locator.asking.push(id)));
    // SAFETY: the CLI gives an app with this capability its
    // NSLocationWhenInUseUsageDescription, which the request needs.
    unsafe { manager.requestWhenInUseAuthorization() };
}

fn current(id: CallId) {
    let manager = manager();
    if !granted(status(&manager)) {
        let refused = Error::new(
            ErrorKind::Capability,
            "location.current needs the person's permission to use their location",
            "call location.requestPermission first; if the person declined, \
                settings.open shows them where to allow it",
        );
        bridge::answer(id, Err(refused));
        return;
    }
    LOCATOR.with_borrow_mut(|locator| locator.as_mut().map(|locator| locator.locating.push(id)));
    // SAFETY: the app has the person's permission, checked above.
    unsafe { manager.requestLocation() };
}

fn authorization_changed(manager: &CLLocationManager) {
    let status = status(manager);
    // CoreLocation also reports the status when it makes the manager, before
    // the person answers.
    if status == CLAuthorizationStatus::NotDetermined {
        return;
    }
    let asking = LOCATOR
        .with_borrow_mut(|locator| Some(mem::take(&mut locator.as_mut()?.asking)))
        .into_iter()
        .flatten();
    for id in asking {
        bridge::answer(id, Ok(json!({ "granted": granted(status) })));
    }
}

/// Answers every waiting `location.current`.
fn located(result: &Result<Value, Error>) {
    let locating = LOCATOR
        .with_borrow_mut(|locator| Some(mem::take(&mut locator.as_mut()?.locating)))
        .into_iter()
        .flatten();
    for id in locating {
        bridge::answer(id, result.clone());
    }
}

/// `altitude` is `null` when iOS does not know it.
fn position(location: &CLLocation) -> Value {
    // SAFETY: a CLLocation is immutable.
    let coordinate = unsafe { location.coordinate() };
    // SAFETY: a CLLocation is immutable.
    let accuracy = unsafe { location.horizontalAccuracy() };
    // SAFETY: a CLLocation is immutable.
    let altitude = unsafe { location.altitude() };
    // SAFETY: a CLLocation is immutable.
    let altitude_accuracy = unsafe { location.verticalAccuracy() };
    // SAFETY: a CLLocation is immutable.
    let timestamp = unsafe { location.timestamp() };
    let known = altitude_accuracy >= 0.0;
    json!({
        "latitude": coordinate.latitude,
        "longitude": coordinate.longitude,
        "accuracy": accuracy,
        "altitude": known.then_some(altitude),
        "altitudeAccuracy": known.then_some(altitude_accuracy),
        "timestamp": timestamp.timeIntervalSince1970() * MILLISECONDS_PER_SECOND,
    })
}
