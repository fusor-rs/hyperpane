use super::scene::SceneDelegate;
use block2::DynBlock;
use hyperpane_core::{BACKGROUND_MODES, Capability, Host, REMOTE_NOTIFICATION_MODE, RemoteProxy};
use hyperpane_ios_std::push;
use objc2::{
    ClassType, MainThreadMarker, MainThreadOnly, define_class, rc::Retained,
    runtime::NSObjectProtocol,
};
use objc2_foundation::{NSArray, NSBundle, NSData, NSDictionary, NSError, NSString};
use objc2_ui_kit::{
    UIApplication, UIApplicationDelegate, UIBackgroundFetchResult, UIResponder,
    UISceneConfiguration, UISceneConnectionOptions, UISceneSession,
};
use std::{cell::RefCell, rc::Rc};

thread_local! {
    /// The host `run` was given, until the scene delegate shows it.
    pub(super) static PENDING: RefCell<Option<Host>> = const { RefCell::new(None) };
    /// The host library's proxy for the remote origins, if it runs one.
    pub(super) static PROXY: RefCell<Option<Rc<dyn RemoteProxy>>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(UIResponder))]
    #[thread_kind = MainThreadOnly]
    #[name = "HyperpaneAppDelegate"]
    struct AppDelegate;

    unsafe impl NSObjectProtocol for AppDelegate {}

    unsafe impl UIApplicationDelegate for AppDelegate {
        #[unsafe(method(application:didFinishLaunchingWithOptions:))]
        fn did_finish_launching(
            &self,
            _application: &UIApplication,
            _options: Option<&NSDictionary>,
        ) -> bool {
            let categories = PENDING.with_borrow(|host| {
                let config = &host.as_ref()?.config;
                let push = config.capabilities.contains(&Capability::Push);
                push.then(|| config.notification_categories.clone())
            });
            if let Some(categories) = categories {
                push::install(self.mtm(), &categories);
            }
            true
        }

        #[unsafe(method(application:didRegisterForRemoteNotificationsWithDeviceToken:))]
        fn did_register(&self, _application: &UIApplication, token: &NSData) {
            push::registered(token);
        }

        #[unsafe(method(application:didFailToRegisterForRemoteNotificationsWithError:))]
        fn did_fail_to_register(&self, _application: &UIApplication, error: &NSError) {
            push::registration_failed(error);
        }

        #[unsafe(method_id(application:configurationForConnectingSceneSession:options:))]
        fn configuration(
            &self,
            _application: &UIApplication,
            session: &UISceneSession,
            _options: &UISceneConnectionOptions,
        ) -> Retained<UISceneConfiguration> {
            let configuration = UISceneConfiguration::configurationWithName_sessionRole(
                None,
                &session.role(),
                self.mtm(),
            );
            // SAFETY: SceneDelegate is a UIResponder that implements UIWindowSceneDelegate.
            unsafe { configuration.setDelegateClass(Some(SceneDelegate::class())) };
            configuration
        }
    }
);

// iOS logs a warning at launch when the delegate answers background
// notifications but `Info.plist` lacks the remote-notification mode, so only
// this subclass does.
define_class!(
    #[unsafe(super(AppDelegate, UIResponder))]
    #[thread_kind = MainThreadOnly]
    #[name = "HyperpaneBackgroundAppDelegate"]
    struct BackgroundAppDelegate;

    unsafe impl NSObjectProtocol for BackgroundAppDelegate {}

    unsafe impl UIApplicationDelegate for BackgroundAppDelegate {
        #[unsafe(method(application:didReceiveRemoteNotification:fetchCompletionHandler:))]
        fn did_receive_remote_notification(
            &self,
            _application: &UIApplication,
            user_info: &NSDictionary,
            handler: &DynBlock<dyn Fn(UIBackgroundFetchResult)>,
        ) {
            push::background(user_info, handler);
        }
    }
);

/// The app's entry point: the CLI links it into each app's executable from the
/// host library. UIKit reads the arguments itself. A host library of the
/// app's own turns the `main` feature off and exports its own.
#[cfg(feature = "main")]
mod entry {
    use std::ffi::{c_char, c_int};
    use std::process::ExitCode;

    /// What `main` returns when the host cannot start, as `ExitCode::FAILURE` does.
    const EXIT_FAILURE: c_int = 1;

    #[unsafe(no_mangle)]
    extern "C" fn main(_argc: c_int, _argv: *mut *mut c_char) -> c_int {
        // `start` returns only when the host cannot start, always with
        // `ExitCode::FAILURE`, which has no integer form to pass on.
        let _: ExitCode = crate::start();
        EXIT_FAILURE
    }
}

/// Runs UIKit with the host's delegates. The host is opened before, so its
/// loopback listener, if any, already runs on its own thread.
pub(crate) fn run(host: Host, proxy: Option<Box<dyn RemoteProxy>>) -> ! {
    let main_thread =
        MainThreadMarker::new().expect("the host's main function runs on the main thread");
    PENDING.set(Some(host));
    PROXY.set(proxy.map(Rc::from));
    let class = if wakes_for_notifications() {
        BackgroundAppDelegate::class()
    } else {
        AppDelegate::class()
    };
    let delegate = NSString::from_class(class);
    UIApplication::main(None, Some(&delegate), main_thread)
}

/// Whether the app's `Info.plist` lists the remote-notification background mode.
fn wakes_for_notifications() -> bool {
    let key = NSString::from_str(BACKGROUND_MODES);
    // An app without background modes has no such key, and iOS reads no modes
    // from a value that is not an array.
    let Some(modes) = NSBundle::mainBundle().objectForInfoDictionaryKey(&key) else {
        return false;
    };
    let Ok(modes) = modes.downcast::<NSArray>() else {
        return false;
    };
    modes.iter().any(|mode| {
        mode.downcast_ref::<NSString>()
            .is_some_and(|mode| mode.to_string() == REMOTE_NOTIFICATION_MODE)
    })
}
