use super::app::PENDING;
use crate::{
    Error, ErrorKind,
    bridge::{self, HostEvent},
    host,
};
use objc2::{
    MainThreadMarker, MainThreadOnly, define_class, rc::Retained, runtime::NSObjectProtocol,
};
use objc2_ui_kit::{
    UIResponder, UIScene, UISceneConnectionOptions, UISceneDelegate, UISceneSession, UIView,
    UIViewController, UIWindow, UIWindowScene, UIWindowSceneDelegate,
};
use std::{cell::RefCell, ffi::c_void, process, ptr::NonNull};
use wry::{
    WebView,
    raw_window_handle::{
        HandleError, HasWindowHandle, RawWindowHandle, UiKitWindowHandle, WindowHandle,
    },
};

thread_local! {
    /// UIKit keeps no strong reference to a scene's window.
    static SHOWN: RefCell<Option<(Retained<UIWindow>, WebView)>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(UIResponder))]
    #[thread_kind = MainThreadOnly]
    #[name = "HyperpaneSceneDelegate"]
    pub(super) struct SceneDelegate;

    unsafe impl NSObjectProtocol for SceneDelegate {}

    unsafe impl UISceneDelegate for SceneDelegate {
        #[unsafe(method(scene:willConnectToSession:options:))]
        fn will_connect(
            &self,
            scene: &UIScene,
            _session: &UISceneSession,
            _options: &UISceneConnectionOptions,
        ) {
            if let Err(error) = show(scene, self.mtm()) {
                bridge::emit(&HostEvent::Error(error));
                process::exit(1);
            }
        }
    }

    unsafe impl UIWindowSceneDelegate for SceneDelegate {}
);

/// Gives the first window scene a window whose root view holds the web view.
fn show(scene: &UIScene, main_thread: MainThreadMarker) -> Result<(), Error> {
    let Some(window_scene) = scene.downcast_ref::<UIWindowScene>() else {
        return Ok(());
    };
    let Some(host) = PENDING.take() else {
        return Ok(());
    };
    let window = UIWindow::initWithWindowScene(main_thread.alloc(), window_scene);
    let controller = UIViewController::new(main_thread);
    window.setRootViewController(Some(&controller));
    window.makeKeyAndVisible();
    let view = controller.view().ok_or_else(|| {
        Error::new(
            ErrorKind::Host,
            "the window's view controller has no view",
            "restart the app",
        )
    })?;
    let webview = host.web_view(&ViewHandle(view), reload)?;
    SHOWN.set(Some((window, webview)));
    Ok(())
}

fn reload() {
    SHOWN.with_borrow(|shown| {
        if let Some((_, webview)) = shown {
            host::reload(webview);
        }
    });
}

/// The root view controller's view, which wry builds the web view into.
struct ViewHandle(Retained<UIView>);

impl HasWindowHandle for ViewHandle {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let view = NonNull::from(&*self.0).cast::<c_void>();
        let raw = RawWindowHandle::UiKit(UiKitWindowHandle::new(view));
        // SAFETY: the handle borrows self, which holds a strong reference to the view.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}
