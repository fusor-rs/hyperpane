mod categories;

use block2::{DynBlock, RcBlock};
use dispatch2::DispatchQueue;
use hyperpane_core::{
    Error, ErrorKind, HostEvent, NotificationCategory,
    bridge::{self, CallId, Launch, NativeCall, NotificationResponse},
    emit,
};
use objc2::{
    MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{
    NSData, NSDictionary, NSError, NSJSONReadingOptions, NSJSONSerialization, NSJSONWritingOptions,
    NSString, NSUUID,
};
use objc2_ui_kit::{UIApplication, UIBackgroundFetchResult, UISceneConnectionOptions};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
    UNTextInputNotificationResponse, UNTimeIntervalNotificationTrigger, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::cell::RefCell;

const RECEIVED_EVENT: &str = "push.received";
const OPENED_EVENT: &str = "push.opened";
const BACKGROUND_EVENT: &str = "push.background";
const CALLS_REMEDY: &str =
    "use the calls and arguments docs/capabilities.md lists under \"Push notifications\"";
const FAILURE_REMEDY: &str =
    "check the app's notification settings; docs/capabilities.md says what the simulator supports";

thread_local! {
    /// The notification center keeps only a weak reference to its delegate.
    static DELEGATE: RefCell<Option<Retained<NotificationDelegate>>> =
        const { RefCell::new(None) };
    /// The `push.register` calls that wait for APNs to answer.
    static REGISTERING: RefCell<Vec<CallId>> = const { RefCell::new(Vec::new()) };
    /// The request identifiers of the responses the page has, through
    /// `app.launch` or `push.opened`. UIKit reports the response that
    /// launched the app to the scene and to the delegate, in an order it does
    /// not document; the first report reaches the page.
    static REPORTED: RefCell<Vec<Retained<NSString>>> = const { RefCell::new(Vec::new()) };
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Permission {
    alert: bool,
    badge: bool,
    sound: bool,
}

#[derive(Deserialize)]
struct Badge {
    count: isize,
}

#[derive(Deserialize)]
struct Schedule {
    title: String,
    body: String,
    seconds: f64,
    #[serde(default)]
    data: Map<String, Value>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HyperpaneNotificationDelegate"]
    struct NotificationDelegate;

    unsafe impl NSObjectProtocol for NotificationDelegate {}

    unsafe impl UNUserNotificationCenterDelegate for NotificationDelegate {
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            notification: &UNNotification,
            handler: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            received(notification);
            handler
                .call((UNNotificationPresentationOptions::Banner
                    | UNNotificationPresentationOptions::List,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            handler: &DynBlock<dyn Fn()>,
        ) {
            opened(response);
            handler.call(());
        }
    }
);

/// Makes the host the notification center's delegate, which UIKit requires
/// before the app finishes launching, and registers the app's notification
/// categories.
pub fn install(main_thread: MainThreadMarker, categories: &[NotificationCategory]) {
    // SAFETY: NotificationDelegate adds no instance variables to NSObject, so
    // NSObject's init initializes it.
    let delegate: Retained<NotificationDelegate> =
        unsafe { msg_send![NotificationDelegate::alloc(main_thread), init] };
    UNUserNotificationCenter::currentNotificationCenter()
        .setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    DELEGATE.set(Some(delegate));
    categories::register(categories);
}

/// Runs a `push.*` call, which answers through [`bridge::answer`].
pub(crate) fn call(call: &NativeCall) {
    let id = call.id;
    let started = match call.name.as_str() {
        "push.requestPermission" => call
            .arguments(CALLS_REMEDY)
            .map(|permission| request_permission(id, &permission)),
        "push.register" => {
            register(id);
            Ok(())
        }
        "push.setBadge" => call
            .arguments(CALLS_REMEDY)
            .map(|badge: Badge| set_badge(id, badge.count)),
        "push.schedule" => call
            .arguments(CALLS_REMEDY)
            .and_then(|schedule| self::schedule(id, &schedule)),
        _ => Err(call.unknown(CALLS_REMEDY)),
    };
    if let Err(error) = started {
        bridge::answer(id, Err(error));
    }
}

/// The response to the notification that launched the app, from the scene's
/// connection options.
pub fn launch(options: &UISceneConnectionOptions) -> Option<Launch> {
    let response = options.notificationResponse()?;
    if !first_report(&response) {
        return None;
    }
    match notification_response(&response) {
        Ok(response) => Some(Launch::Notification(response)),
        Err(error) => {
            emit(&HostEvent::Error(error));
            None
        }
    }
}

/// APNs gave the app its device token: answers every waiting `push.register`.
pub fn registered(token: &NSData) {
    let token: String = token
        .to_vec()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    for id in REGISTERING.take() {
        bridge::answer(id, Ok(json!({ "token": token })));
    }
}

/// A remote notification with `content-available`, which iOS hands the app in
/// the foreground or in the background: the page receives it now, or once it
/// runs. The handler is called at once, because the page cannot ask iOS for
/// more time.
pub fn background(user_info: &NSDictionary, handler: &DynBlock<dyn Fn(UIBackgroundFetchResult)>) {
    let result = match json(user_info) {
        Ok(info) => {
            bridge::event(BACKGROUND_EVENT, json!({ "userInfo": info }));
            UIBackgroundFetchResult::NewData
        }
        Err(error) => {
            emit(&HostEvent::Error(error));
            UIBackgroundFetchResult::Failed
        }
    };
    handler.call((result,));
}

pub fn registration_failed(error: &NSError) {
    for id in REGISTERING.take() {
        let failure = Error::new(
            ErrorKind::Capability,
            format!("APNs registration failed: {}", error.localizedDescription()),
            "bundle the app with hyperpane, which links the aps-environment entitlement \
                into an app that declares \"push\"",
        );
        bridge::answer(id, Err(failure));
    }
}

fn request_permission(id: CallId, permission: &Permission) {
    let mut options = UNAuthorizationOptions::empty();
    options.set(UNAuthorizationOptions::Alert, permission.alert);
    options.set(UNAuthorizationOptions::Badge, permission.badge);
    options.set(UNAuthorizationOptions::Sound, permission.sound);
    let completion = RcBlock::new(move |granted: Bool, error: *mut NSError| {
        let result = match failure(error, "push.requestPermission") {
            Some(error) => Err(error),
            None => Ok(json!({ "granted": granted.as_bool() })),
        };
        answer_on_main(id, result);
    });
    UNUserNotificationCenter::currentNotificationCenter()
        .requestAuthorizationWithOptions_completionHandler(options, &completion);
}

fn register(id: CallId) {
    REGISTERING.with_borrow_mut(|calls| calls.push(id));
    let main_thread =
        MainThreadMarker::new().expect("WebKit calls the host's IPC handler on the main thread");
    UIApplication::sharedApplication(main_thread).registerForRemoteNotifications();
}

fn set_badge(id: CallId, count: isize) {
    UNUserNotificationCenter::currentNotificationCenter()
        .setBadgeCount_withCompletionHandler(count, Some(&completion(id, "push.setBadge")));
}

fn schedule(id: CallId, schedule: &Schedule) -> Result<(), Error> {
    // UNTimeIntervalNotificationTrigger raises an exception for an interval of 0 or less.
    if schedule.seconds <= 0.0 {
        return Err(Error::new(
            ErrorKind::Capability,
            format!(
                "push.schedule needs seconds above 0, not {}",
                schedule.seconds
            ),
            CALLS_REMEDY,
        ));
    }
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&schedule.title));
    content.setBody(&NSString::from_str(&schedule.body));
    let user_info = dictionary(&schedule.data)?;
    // SAFETY: UNNotificationContent.h declares userInfo an NSDictionary of any keys and values.
    unsafe { content.setUserInfo(&user_info) };
    let trigger =
        UNTimeIntervalNotificationTrigger::triggerWithTimeInterval_repeats(schedule.seconds, false);
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSUUID::UUID().UUIDString(),
        &content,
        Some(&trigger),
    );
    UNUserNotificationCenter::currentNotificationCenter()
        .addNotificationRequest_withCompletionHandler(
            &request,
            Some(&completion(id, "push.schedule")),
        );
    Ok(())
}

fn received(notification: &UNNotification) {
    // UIKit calls this only for an app in the foreground, whose scene shows the page.
    match json(&notification.request().content().userInfo()) {
        Ok(info) => bridge::event(RECEIVED_EVENT, json!({ "userInfo": info })),
        Err(error) => emit(&HostEvent::Error(error)),
    }
}

/// A response to a notification, which the page receives now or once it
/// runs: iOS hands the app an action without `foreground` in the background,
/// launching it without a scene if it is not running.
fn opened(response: &UNNotificationResponse) {
    if !first_report(response) {
        return;
    }
    match notification_response(response) {
        Ok(response) => bridge::event(OPENED_EVENT, json!(response)),
        Err(error) => emit(&HostEvent::Error(error)),
    }
}

/// Records `response` in [`REPORTED`]; false if it was there.
fn first_report(response: &UNNotificationResponse) -> bool {
    let identifier = response.notification().request().identifier();
    REPORTED.with_borrow_mut(|reported| {
        let first = !reported.contains(&identifier);
        if first {
            reported.push(identifier);
        }
        first
    })
}

fn notification_response(response: &UNNotificationResponse) -> Result<NotificationResponse, Error> {
    let reply = response.downcast_ref::<UNTextInputNotificationResponse>();
    Ok(NotificationResponse {
        action: response.actionIdentifier().to_string(),
        user_info: json(&response.notification().request().content().userInfo())?,
        text: reply.map(|reply| reply.userText().to_string()),
    })
}

/// A notification's `userInfo` as JSON.
fn json(info: &NSDictionary) -> Result<Value, Error> {
    let unreadable = |detail: String| {
        Error::new(
            ErrorKind::Capability,
            format!("cannot read a notification's userInfo as JSON: {detail}"),
            "send notifications whose payload is JSON",
        )
    };
    let object: &AnyObject = info;
    // SAFETY: isValidJSONObject accepts any object.
    if !unsafe { NSJSONSerialization::isValidJSONObject(object) } {
        return Err(unreadable("it holds values JSON cannot represent".into()));
    }
    // SAFETY: isValidJSONObject accepted the object, so serializing it does not raise.
    let data = unsafe {
        NSJSONSerialization::dataWithJSONObject_options_error(object, NSJSONWritingOptions::empty())
    }
    .map_err(|error| unreadable(error.localizedDescription().to_string()))?;
    serde_json::from_slice(&data.to_vec()).map_err(|error| unreadable(error.to_string()))
}

fn dictionary(data: &Map<String, Value>) -> Result<Retained<NSDictionary>, Error> {
    let invalid = |detail: String| {
        Error::new(
            ErrorKind::Capability,
            format!("push.schedule cannot use data as userInfo: {detail}"),
            CALLS_REMEDY,
        )
    };
    let json = serde_json::to_vec(data).expect("a JSON map serializes");
    let object = NSJSONSerialization::JSONObjectWithData_options_error(
        &NSData::with_bytes(&json),
        NSJSONReadingOptions::empty(),
    )
    .map_err(|error| invalid(error.localizedDescription().to_string()))?;
    object
        .downcast::<NSDictionary>()
        .map_err(|_| invalid("it is not an object".into()))
}

/// A completion handler that answers call `id` with `null`, or with the error
/// it reports.
fn completion(id: CallId, call: &'static str) -> RcBlock<dyn Fn(*mut NSError)> {
    RcBlock::new(move |error: *mut NSError| {
        answer_on_main(id, failure(error, call).map_or(Ok(Value::Null), Err));
    })
}

/// The error a completion handler received, if any.
fn failure(error: *mut NSError, call: &str) -> Option<Error> {
    // SAFETY: UserNotifications passes nil or an NSError that lives while the handler runs.
    let error = unsafe { error.as_ref() }?;
    Some(Error::new(
        ErrorKind::Capability,
        format!("{call} failed: {}", error.localizedDescription()),
        FAILURE_REMEDY,
    ))
}

/// UserNotifications may run completion handlers on another queue, and the
/// bridge lives on the main thread.
fn answer_on_main(id: CallId, result: Result<Value, Error>) {
    DispatchQueue::main().exec_async(move || bridge::answer(id, result));
}
