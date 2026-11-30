use super::{
    app::{PENDING, PROXY},
    keyboard,
};
use crate::webview;
use hyperpane_core::{
    Error, ErrorKind, HostEvent,
    bridge::{self, Launch},
    emit,
};
use hyperpane_core::{ProxyEndpoint, RemoteOrigin};
use hyperpane_ios_std::{IosCapabilities, proxy, push};
use objc2::{
    MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
    runtime::NSObjectProtocol,
};
use objc2_foundation::NSSet;
use objc2_ui_kit::{
    UIOpenURLContext, UIResponder, UIScene, UISceneConnectionOptions, UISceneDelegate,
    UISceneSession, UIView, UIViewController, UIWindow, UIWindowScene, UIWindowSceneDelegate,
};
use std::{cell::RefCell, ffi::c_void, process, ptr::NonNull, rc::Rc};
use wry::raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, UiKitWindowHandle, WindowHandle,
};

thread_local! {
    /// UIKit keeps no strong reference to a scene's window.
    static WINDOW: RefCell<Option<Retained<UIWindow>>> = const { RefCell::new(None) };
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
            options: &UISceneConnectionOptions,
        ) {
            if let Err(error) = show(scene, launch(options), self.mtm()) {
                emit(&HostEvent::Error(error));
                process::exit(1);
            }
        }

        #[unsafe(method(sceneWillEnterForeground:))]
        fn will_enter_foreground(&self, _scene: &UIScene) {
            resume_proxy();
        }

        #[unsafe(method(scene:openURLContexts:))]
        fn open_url_contexts(&self, _scene: &UIScene, contexts: &NSSet<UIOpenURLContext>) {
            for url in urls(contexts) {
                bridge::opened(&url);
            }
        }
    }

    unsafe impl UIWindowSceneDelegate for SceneDelegate {}
);

/// Gives the first window scene a window whose root view holds the web view.
fn show(
    scene: &UIScene,
    launch: Option<Launch>,
    main_thread: MainThreadMarker,
) -> Result<(), Error> {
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
    let proxy = PROXY.with_borrow(Clone::clone);
    if let Some(proxy) = &proxy {
        point_at(&host.config.remote_origins, &proxy.endpoint());
    }
    let capabilities = Rc::new(IosCapabilities::new(
        host.config.capabilities.clone(),
        proxy,
    ));
    keyboard::hide_form_accessory();
    webview::show(host, &ViewHandle(view), launch, capabilities)?;
    WINDOW.set(Some(window));
    Ok(())
}

thread_local! {
    /// The remote origins' domains and where the proxy listened, as the web
    /// view was last pointed.
    static POINTED: RefCell<Option<(Vec<String>, ProxyEndpoint)>> = const { RefCell::new(None) };
}

/// Sends the web view's connections to the app's remote origins through
/// the proxy at `endpoint`.
fn point_at(origins: &[RemoteOrigin], endpoint: &ProxyEndpoint) {
    let domains: Vec<String> = origins
        .iter()
        .map(|origin| origin.domain().to_owned())
        .collect();
    let borrowed: Vec<&str> = domains.iter().map(String::as_str).collect();
    proxy::apply(endpoint, &borrowed);
    POINTED.set(Some((domains, endpoint.clone())));
}

/// Has the proxy listen again after the app was suspended, and points the
/// web view at it again if it moved.
fn resume_proxy() {
    let Some(proxy) = PROXY.with_borrow(Clone::clone) else {
        return;
    };
    let endpoint = proxy.resumed();
    POINTED.with_borrow_mut(|pointed| {
        let Some((domains, last)) = pointed else {
            return;
        };
        if *last != endpoint {
            let borrowed: Vec<&str> = domains.iter().map(String::as_str).collect();
            proxy::apply(&endpoint, &borrowed);
            *last = endpoint;
        }
    });
}

/// The URL or the notification that launched the app, which `app.launch`
/// returns.
fn launch(options: &UISceneConnectionOptions) -> Option<Launch> {
    // UISceneOptions.h declares URLContexts nonnull; UIKit returns nil when no URL opened the app.
    // SAFETY: URLContexts takes no arguments and returns an NSSet of UIOpenURLContext or nil.
    let contexts: Option<Retained<NSSet<UIOpenURLContext>>> =
        unsafe { msg_send![options, URLContexts] };
    let url = contexts.and_then(|contexts| urls(&contexts).next());
    url.map(Launch::Url).or_else(|| push::launch(options))
}

fn urls(contexts: &NSSet<UIOpenURLContext>) -> impl Iterator<Item = String> {
    contexts
        .iter()
        .filter_map(|context| context.URL().absoluteString())
        .map(|url| url.to_string())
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
