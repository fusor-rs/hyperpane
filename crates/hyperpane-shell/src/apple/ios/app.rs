use super::scene::SceneDelegate;
use crate::host::Host;
use objc2::{
    ClassType, MainThreadMarker, MainThreadOnly, define_class, rc::Retained,
    runtime::NSObjectProtocol,
};
use objc2_foundation::NSString;
use objc2_ui_kit::{
    UIApplication, UIApplicationDelegate, UIResponder, UISceneConfiguration,
    UISceneConnectionOptions, UISceneSession,
};
use std::cell::RefCell;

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

/// Runs UIKit with the host's delegates. The host is opened before, so its
/// loopback listener, if any, already runs on its own thread.
pub(crate) fn run(host: Host) -> ! {
    let main_thread =
        MainThreadMarker::new().expect("the host's main function runs on the main thread");
    PENDING.set(Some(host));
    let delegate = NSString::from_class(AppDelegate::class());
    UIApplication::main(None, Some(&delegate), main_thread)
}
