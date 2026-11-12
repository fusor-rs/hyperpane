use super::scene::SceneDelegate;
use block2::DynBlock;
use hyperpane_core::{Capability, Host};
use hyperpane_ios_std::push;
use objc2::{
    ClassType, MainThreadMarker, MainThreadOnly, define_class, rc::Retained,
    runtime::NSObjectProtocol,
};
use objc2_foundation::{NSData, NSDictionary, NSError, NSString};
use objc2_ui_kit::{
    UIApplication, UIApplicationDelegate, UIBackgroundFetchResult, UIResponder,
    UISceneConfiguration, UISceneConnectionOptions, UISceneSession,
};
use std::{
    cell::RefCell,
    ffi::{c_char, c_int},
};

/// What `main` returns when the host cannot start, as `ExitCode::FAILURE` does.
const EXIT_FAILURE: c_int = 1;

thread_local! {
    /// The host `run` was given, until the scene delegate shows it.
    pub(super) static PENDING: RefCell<Option<Host>> = const { RefCell::new(None) };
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

        #[unsafe(method(application:didReceiveRemoteNotification:fetchCompletionHandler:))]
        fn did_receive_remote_notification(
            &self,
            _application: &UIApplication,
            user_info: &NSDictionary,
            handler: &DynBlock<dyn Fn(UIBackgroundFetchResult)>,
        ) {
            push::background(user_info, handler);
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

/// The app's entry point: the CLI links it into each app's executable from the
/// host library. UIKit reads the arguments itself.
#[unsafe(no_mangle)]
extern "C" fn main(_argc: c_int, _argv: *mut *mut c_char) -> c_int {
    crate::start();
    EXIT_FAILURE
}

/// Runs UIKit with the host's delegates. The host is opened before, so its
/// loopback listener, if any, already runs on its own thread.
pub(crate) fn run(host: Host) -> ! {
    let main_thread =
        MainThreadMarker::new().expect("the host's main function runs on the main thread");
    PENDING.set(Some(host));
    let delegate = NSString::from_class(AppDelegate::class());
    UIApplication::main(None, Some(&delegate), main_thread)
}
