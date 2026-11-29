use crate::answer_on_main;
use hyperpane_core::{
    Error, ErrorKind, ProxyEndpoint, RemoteProxy,
    bridge::{self, NativeCall},
};
use objc2::{class, msg_send, rc::Retained, runtime::NSObject};
use objc2_foundation::NSArray;
use serde_json::Value;
use std::{
    ffi::{CString, c_char},
    ptr,
};

const CALLS_REMEDY: &str = "use the calls docs/capabilities.md lists under \"Proxy\"";
const LOOPBACK: &str = "127.0.0.1";

// Network/proxy_config.h and Network/endpoint.h, iOS 17. Each create function
// returns an object the caller owns.
#[link(name = "Network", kind = "framework")]
unsafe extern "C" {
    fn nw_endpoint_create_host(hostname: *const c_char, port: *const c_char) -> *mut NSObject;
    fn nw_proxy_config_create_http_connect(
        proxy_endpoint: *mut NSObject,
        proxy_tls_options: *mut NSObject,
    ) -> *mut NSObject;
    fn nw_proxy_config_add_match_domain(config: *mut NSObject, match_domain: *const c_char);
    fn nw_proxy_config_set_username_and_password(
        config: *mut NSObject,
        username: *const c_char,
        password: *const c_char,
    );
}

/// Sends the web view's connections to `domains` through the proxy at
/// `endpoint`, with its credential. Set on the default data store, which the
/// web view uses, before the web view exists and again when it moves.
pub fn apply(endpoint: &ProxyEndpoint, domains: &[&str]) {
    let text = |value: &str| CString::new(value).expect("proxy settings hold no NUL byte");
    let (host, port) = (text(LOOPBACK), text(&endpoint.port.to_string()));
    let (user, password) = (text(&endpoint.user), text(&endpoint.password));
    // SAFETY: both strings are NUL-terminated and outlive the call, which returns an owned endpoint.
    let proxy_endpoint = unsafe { nw_endpoint_create_host(host.as_ptr(), port.as_ptr()) };
    // SAFETY: the endpoint was just created; no TLS options asks for a plain proxy.
    let config = unsafe { nw_proxy_config_create_http_connect(proxy_endpoint, ptr::null_mut()) };
    // SAFETY: the configuration retained the endpoint, so this reference is released.
    let _endpoint = unsafe { Retained::from_raw(proxy_endpoint) };
    for domain in domains {
        let domain = text(domain);
        // SAFETY: the configuration is alive and the domain NUL-terminated.
        unsafe { nw_proxy_config_add_match_domain(config, domain.as_ptr()) };
    }
    // SAFETY: the configuration is alive and both strings NUL-terminated.
    unsafe { nw_proxy_config_set_username_and_password(config, user.as_ptr(), password.as_ptr()) };
    // SAFETY: the create function returned an owned, non-null object.
    let config =
        unsafe { Retained::from_raw(config) }.expect("Network creates the proxy configuration");
    let configurations = NSArray::from_retained_slice(&[config]);
    // SAFETY: defaultDataStore takes no arguments and returns the shared store, iOS 9.
    let store: Retained<NSObject> =
        unsafe { msg_send![class!(WKWebsiteDataStore), defaultDataStore] };
    // SAFETY: proxyConfigurations takes an array of nw_proxy_config_t, iOS 17.
    let () = unsafe { msg_send![&store, setProxyConfigurations: &*configurations] };
}

/// Hands a `proxy.*` call to the app's proxy, which answers from any thread.
pub(crate) fn call(call: &NativeCall, proxy: Option<&dyn RemoteProxy>) {
    let Some(proxy) = proxy else {
        let missing = Error::new(
            ErrorKind::Capability,
            format!("{} needs a host library that runs a proxy", call.name),
            "build the app with a host library that passes one to start_with",
        );
        bridge::answer(call.id, Err(missing));
        return;
    };
    let id = call.id;
    let name = call.name.trim_start_matches("proxy.");
    match call.arguments::<Value>(CALLS_REMEDY) {
        Ok(arguments) => proxy.call(
            name,
            arguments,
            Box::new(move |result| answer_on_main(id, result)),
        ),
        Err(error) => bridge::answer(id, Err(error)),
    }
}
