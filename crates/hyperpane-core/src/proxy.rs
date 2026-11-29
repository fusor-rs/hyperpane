//! A proxy that an app's own host library runs on loopback for the app's
//! remote origins, such as a tunnel to a server at home. The host points
//! the web view's connections to those origins at it, and hands it the
//! page's `proxy.*` calls, which configure it.

use crate::Error;
use serde_json::Value;

/// Where the proxy listens on loopback, and the credential it asks every
/// connection for, made at each start so other apps can't use it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxyEndpoint {
    pub port: u16,
    pub user: String,
    pub password: String,
}

/// How a proxy answers a page's call, from any thread, once.
pub type ProxyAnswer = Box<dyn FnOnce(Result<Value, Error>) + Send>;

/// What a host library gives `hyperpane_apple::start_with`.
pub trait RemoteProxy {
    /// Where it listens now.
    fn endpoint(&self) -> ProxyEndpoint;
    /// The app came back to the foreground, where iOS may have reclaimed the
    /// listening socket of a suspended app: listen again if so, and say
    /// where.
    fn resumed(&self) -> ProxyEndpoint;
    /// Answers the page's call `proxy.<name>`.
    fn call(&self, name: &str, arguments: Value, answer: ProxyAnswer);
}
