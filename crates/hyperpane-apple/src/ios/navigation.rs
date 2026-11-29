use hyperpane_core::AppOrigins;
use hyperpane_ios_std::trust::{self, ChallengeHandler};
use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject, NSObjectProtocol, Sel},
};
use objc2_foundation::NSURLAuthenticationChallenge;
use std::cell::RefCell;
use wry::{WebView, WebViewExtIOS};

struct Ivars {
    /// The delegate wry set, which answers every other message.
    wry: Retained<NSObject>,
    origins: AppOrigins,
}

// wry 0.57's navigation delegate answers no authentication challenge, so this
// one stands in front of it: it answers server-trust challenges and forwards
// every other message to wry's.
define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HyperpaneNavigationDelegate"]
    #[ivars = Ivars]
    struct NavigationDelegate;

    unsafe impl NSObjectProtocol for NavigationDelegate {}

    impl NavigationDelegate {
        // WebKit asks once, when the delegate is set, which methods it answers.
        #[unsafe(method(respondsToSelector:))]
        fn responds_to_selector(&self, selector: Sel) -> bool {
            // SAFETY: respondsToSelector: takes a selector and answers whether this class has it.
            let own: bool = unsafe { msg_send![super(self), respondsToSelector: selector] };
            own || self.ivars().wry.respondsToSelector(selector)
        }

        #[unsafe(method_id(forwardingTargetForSelector:))]
        fn forwarding_target(&self, _selector: Sel) -> Retained<NSObject> {
            self.ivars().wry.clone()
        }

        #[unsafe(method(webView:didReceiveAuthenticationChallenge:completionHandler:))]
        fn did_receive_challenge(
            &self,
            _web_view: &AnyObject,
            challenge: &NSURLAuthenticationChallenge,
            handler: &ChallengeHandler,
        ) {
            trust::answer(&self.ivars().origins, challenge, handler);
        }
    }
);

thread_local! {
    /// WebKit keeps no strong reference to its navigation delegate.
    static DELEGATE: RefCell<Option<Retained<NavigationDelegate>>> = const { RefCell::new(None) };
}

/// Has the web view answer the server-trust challenges of `origins` with
/// their pins, through a delegate in front of wry's.
pub(crate) fn answer_challenges(webview: &WebView, origins: AppOrigins) {
    let web_view = webview.webview();
    // SAFETY: navigationDelegate takes no arguments and returns the delegate, iOS 8.
    let wry: Option<Retained<NSObject>> = unsafe { msg_send![&web_view, navigationDelegate] };
    let wry = wry.expect("wry sets a navigation delegate as it builds the web view");
    let delegate = web_view
        .mtm()
        .alloc::<NavigationDelegate>()
        .set_ivars(Ivars { wry, origins });
    // SAFETY: NSObject's init takes no arguments.
    let delegate: Retained<NavigationDelegate> = unsafe { msg_send![super(delegate), init] };
    // SAFETY: setNavigationDelegate: takes an object that answers WKNavigationDelegate, iOS 8.
    let () = unsafe { msg_send![&web_view, setNavigationDelegate: &*delegate] };
    DELEGATE.set(Some(delegate));
}
