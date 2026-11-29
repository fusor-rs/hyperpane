//! The bridge between the page and the host: messages the page posts, calls
//! it makes to native capabilities, and events the host sends it.
//!
//! The host attaches the page with [`attach`] before its web view or its
//! scene can call the bridge: every other function but [`event`] expects the
//! page and panics without it.
mod protocol;

use crate::{AppOrigins, Capability, Error, ErrorKind, HostEvent, emit, origin::url_origin};
use http::Request;
pub use protocol::{CallId, Launch, NativeCall, NotificationResponse};
use protocol::{Event, HostMessage, Outcome, PageMessage};
use serde_json::{Value, json};
use std::{cell::RefCell, error, mem, process, rc::Rc};

/// Defines `window.hyperpane`, the page's side of the bridge; the web view
/// injects it before every other script.
pub const SCRIPT: &str = include_str!("bridge.js");

const LAUNCH_CALL: &str = "app.launch";
const OPENED_EVENT: &str = "app.opened";
const UNKNOWN_CALL_REMEDY: &str = "use a call that docs/consumption.md lists under \"The bridge\"";

/// What the bridge needs of the web view; the tests install one that records.
pub trait Page {
    fn evaluate_script(&self, script: &str) -> Result<(), Box<dyn error::Error>>;
    fn reload(&self) -> Result<(), Box<dyn error::Error>>;
}

/// The native side of capability calls, such as `push.register`. Each
/// platform's host provides one; it answers every call through [`answer`],
/// at once or later.
pub trait Capabilities {
    fn call(&self, call: NativeCall);
}

/// The page the host shows, and the events it has not received yet.
struct Bridge {
    page: Box<dyn Page>,
    origins: AppOrigins,
    launch: Option<Launch>,
    capabilities: Rc<dyn Capabilities>,
    document: u64,
    listening: bool,
    queue: Vec<Event>,
}

thread_local! {
    /// The one owner of the web view. WebKit and UIKit call the host on the main thread.
    static BRIDGE: RefCell<Option<Bridge>> = const { RefCell::new(None) };
    /// Events sent before the host attached the page: iOS reports notifications
    /// to an app it launches in the background, where no scene shows a page.
    static EARLY: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
}

/// Hands the page served from `origin` to the bridge, with what launched the
/// app and the platform's capabilities. The host calls it before its web view
/// or its scene can call any other function of the bridge.
pub fn attach(
    page: Box<dyn Page>,
    origins: AppOrigins,
    launch: Option<Launch>,
    capabilities: Rc<dyn Capabilities>,
) {
    BRIDGE.set(Some(Bridge {
        page,
        origins,
        launch,
        capabilities,
        document: 0,
        listening: false,
        queue: EARLY.take(),
    }));
}

fn with_bridge<T>(action: impl FnOnce(&mut Bridge) -> T) -> T {
    BRIDGE.with_borrow_mut(|bridge| {
        action(bridge.as_mut().expect(
            "the host attaches the page before its web view or its scene can call the bridge",
        ))
    })
}

/// Handles a message the page posted. A capability's call runs after the
/// bridge lets go of the page, so that native code may answer at once.
pub fn receive(request: &Request<String>) {
    match with_bridge(|bridge| bridge.receive(request)) {
        Ok(Some(call)) => with_bridge(|bridge| Rc::clone(&bridge.capabilities)).call(call),
        Ok(None) => {}
        Err(error) => emit(&HostEvent::Error(error)),
    }
}

/// Answers the call `id` that native code took over.
pub fn answer(id: CallId, result: Result<Value, Error>) {
    with_bridge(|bridge| bridge.answer(id, result));
}

/// Sends `app.opened` for a URL that opened the running app.
pub fn opened(url: &str) {
    event(OPENED_EVENT, json!({ "url": url }));
}

/// Sends the page an event, now or when it listens, even when the host has
/// not attached the page yet.
pub fn event(name: &'static str, data: Value) {
    let event = Event { name, data };
    BRIDGE.with_borrow_mut(|bridge| match bridge {
        Some(bridge) => bridge.send(event),
        None => EARLY.with_borrow_mut(|early| early.push(event)),
    });
}

/// A new document replaced the page; it receives events once it listens.
pub fn load_started() {
    with_bridge(Bridge::load_started);
}

/// Reloads after WebKit terminated the page's process, which iOS does to
/// background apps; the history fallback brings back the current route.
pub fn terminated() {
    with_bridge(Bridge::terminated);
}

impl Bridge {
    fn load_started(&mut self) {
        self.listening = false;
        self.document += 1;
    }

    fn terminated(&mut self) {
        self.listening = false;
        if let Err(error) = self.page.reload() {
            emit(&HostEvent::Error(Error::new(
                ErrorKind::WebView,
                format!("cannot reload the page: {error}"),
                "restart the app",
            )));
        }
    }

    /// Refuses messages from frames of origins that are not the app's, such
    /// as a third-party iframe. Returns the capability call to run natively,
    /// if any.
    fn receive(&mut self, request: &Request<String>) -> Result<Option<NativeCall>, Error> {
        let uri = request.uri().to_string();
        let origin = url_origin(&uri);
        if !self.origins.contains(origin) {
            return Err(Error::new(
                ErrorKind::WebView,
                format!(
                    "refused a message from {origin}, which is not the app's origin {}",
                    self.origins.served()
                ),
                "post messages to the host only from the app's own pages",
            ));
        }
        let message = serde_json::from_str(request.body()).map_err(|error| {
            Error::new(
                ErrorKind::WebView,
                format!("the page sent an unknown message: {error}"),
                "post messages of the documented shapes to window.ipc",
            )
        })?;
        match message {
            PageMessage::Report { report } => {
                emit(&HostEvent::Report { report });
                process::exit(0);
            }
            PageMessage::Call { id, name, args } => {
                return Ok(self.call(id, name, args, origin.to_owned()));
            }
            PageMessage::Listen => {
                self.listening = true;
                for event in mem::take(&mut self.queue) {
                    self.evaluate(&HostMessage::Event(event));
                }
            }
        }
        Ok(None)
    }

    /// Answers `app.launch` and calls to no capability; hands a capability's
    /// call back to run natively.
    fn call(
        &mut self,
        number: u64,
        name: String,
        args: Value,
        origin: String,
    ) -> Option<NativeCall> {
        let id = CallId {
            document: self.document,
            number,
        };
        if name == LAUNCH_CALL {
            let launch = json!(self.launch.take());
            self.answer(id, Ok(launch));
            return None;
        }
        let Some(capability) = Capability::of_call(&name) else {
            let unknown = Error::new(
                ErrorKind::Capability,
                format!("the host has no call named {name:?}"),
                UNKNOWN_CALL_REMEDY,
            );
            self.answer(id, Err(unknown));
            return None;
        };
        Some(NativeCall {
            id,
            capability,
            name,
            origin,
            args,
        })
    }

    fn answer(&self, id: CallId, result: Result<Value, Error>) {
        if id.document != self.document {
            return;
        }
        let outcome = match result {
            Ok(value) => Outcome::Ok(value),
            Err(error) => Outcome::Error(error),
        };
        self.evaluate(&HostMessage::Result {
            id: id.number,
            outcome,
        });
    }

    /// Delivers `event` now if the page listens, otherwise when it does.
    fn send(&mut self, event: Event) {
        if self.listening {
            self.evaluate(&HostMessage::Event(event));
        } else {
            self.queue.push(event);
        }
    }

    fn evaluate(&self, message: &HostMessage) {
        let message =
            serde_json::to_string(message).expect("host messages contain only JSON values");
        let script = format!("window.hyperpane.receive({message})");
        if let Err(error) = self.page.evaluate_script(&script) {
            emit(&HostEvent::Error(Error::new(
                ErrorKind::WebView,
                format!("cannot send a message to the page: {error}"),
                "restart the app",
            )));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Capabilities, NativeCall, Page, answer, attach, load_started, opened, receive, with_bridge,
    };
    use crate::{AppOrigins, Error, ErrorKind, RemoteOrigin};
    use http::Request;
    use serde_json::json;
    use std::{cell::RefCell, error, rc::Rc};

    const ORIGIN: &str = "hyperpane://localhost";

    /// Records the scripts the bridge evaluates in the page.
    #[derive(Clone, Default)]
    struct Recording(Rc<RefCell<Vec<String>>>);

    impl Page for Recording {
        fn evaluate_script(&self, script: &str) -> Result<(), Box<dyn error::Error>> {
            self.0.borrow_mut().push(script.to_owned());
            Ok(())
        }

        fn reload(&self) -> Result<(), Box<dyn error::Error>> {
            Ok(())
        }
    }

    struct Unanswered;

    impl Capabilities for Unanswered {
        fn call(&self, _call: NativeCall) {}
    }

    fn attach_recording() -> Recording {
        attach_with_remote(Vec::new())
    }

    fn attach_with_remote(remote: Vec<RemoteOrigin>) -> Recording {
        let recording = Recording::default();
        attach(
            Box::new(recording.clone()),
            AppOrigins::new(ORIGIN.to_owned(), remote),
            None,
            Rc::new(Unanswered),
        );
        recording
    }

    fn message(uri: &str, body: &str) -> Request<String> {
        Request::builder().uri(uri).body(body.to_owned()).unwrap()
    }

    #[derive(Debug)]
    enum Step {
        Opened(&'static str),
        Listen,
        PageStarted,
    }

    #[test]
    fn queued_events_flush_on_listen_in_order() {
        use Step::{Listen, Opened, PageStarted};
        let first = r#"window.hyperpane.receive({"type":"event","name":"app.opened","data":{"url":"consumer://warm/1"}})"#;
        let second = r#"window.hyperpane.receive({"type":"event","name":"app.opened","data":{"url":"consumer://warm/2"}})"#;
        for (steps, delivered) in [
            (vec![Opened("consumer://warm/1")], vec![]),
            (
                vec![
                    Opened("consumer://warm/1"),
                    Opened("consumer://warm/2"),
                    Listen,
                ],
                vec![first, second],
            ),
            (
                vec![
                    Opened("consumer://warm/1"),
                    Listen,
                    Opened("consumer://warm/2"),
                ],
                vec![first, second],
            ),
            (
                vec![Listen, PageStarted, Opened("consumer://warm/1")],
                vec![],
            ),
            (
                vec![Listen, PageStarted, Opened("consumer://warm/1"), Listen],
                vec![first],
            ),
        ] {
            let recording = attach_recording();
            for step in &steps {
                match step {
                    Opened(url) => opened(url),
                    Listen => receive(&message(
                        "hyperpane://localhost/",
                        r#"{"type":"listen","events":["app.opened"]}"#,
                    )),
                    PageStarted => load_started(),
                }
            }
            assert_eq!(*recording.0.borrow(), delivered, "{steps:?}");
        }
    }

    #[test]
    fn events_before_the_page_is_attached_reach_it_when_it_listens() {
        opened("consumer://early");
        let recording = attach_recording();
        assert!(recording.0.borrow().is_empty());
        receive(&message(
            "hyperpane://localhost/",
            r#"{"type":"listen","events":["app.opened"]}"#,
        ));
        assert_eq!(
            *recording.0.borrow(),
            [
                r#"window.hyperpane.receive({"type":"event","name":"app.opened","data":{"url":"consumer://early"}})"#
            ]
        );
    }

    #[test]
    fn messages_from_origins_that_are_not_the_app_s_are_refused() {
        let call = r#"{"type":"call","id":1,"name":"app.launch","args":{}}"#;
        let answered = r#"window.hyperpane.receive({"type":"result","id":1,"ok":null})"#;
        let refused = |origin: &str| {
            Error::new(
                ErrorKind::WebView,
                format!(
                    "refused a message from {origin}, \
                        which is not the app's origin hyperpane://localhost"
                ),
                "post messages to the host only from the app's own pages",
            )
        };
        let stations = RemoteOrigin::try_from("https://*.local".to_owned()).unwrap();
        for (uri, remote, expected) in [
            ("hyperpane://localhost/x", vec![], Ok(())),
            (
                "https://evil.example/",
                vec![],
                Err(refused("https://evil.example")),
            ),
            (
                "https://kitchen.local/",
                vec![],
                Err(refused("https://kitchen.local")),
            ),
            ("https://kitchen.local/", vec![stations.clone()], Ok(())),
            (
                "https://evil.example/",
                vec![stations.clone()],
                Err(refused("https://evil.example")),
            ),
            (
                "https://kitchen.local:8443/",
                vec![stations],
                Err(refused("https://kitchen.local:8443")),
            ),
        ] {
            let recording = attach_with_remote(remote);
            let received = with_bridge(|bridge| bridge.receive(&message(uri, call)));
            assert_eq!(
                received.map(|native| assert!(native.is_none())),
                expected,
                "{uri}"
            );
            let delivered: &[&str] = if expected.is_ok() { &[answered] } else { &[] };
            assert_eq!(*recording.0.borrow(), delivered, "{uri}");
        }
    }

    #[test]
    fn answers_reach_only_the_document_that_called() {
        let call = r#"{"type":"call","id":1,"name":"push.register","args":{}}"#;
        let token = r#"window.hyperpane.receive({"type":"result","id":1,"ok":{"token":"ab"}})"#;
        for (reloaded, delivered) in [(false, vec![token]), (true, vec![])] {
            let recording = attach_recording();
            let native =
                with_bridge(|bridge| bridge.receive(&message("hyperpane://localhost/", call)));
            let native = native.unwrap().expect("push.register runs natively");
            if reloaded {
                load_started();
            }
            answer(native.id, Ok(json!({ "token": "ab" })));
            assert_eq!(*recording.0.borrow(), delivered, "reloaded: {reloaded}");
        }
    }
}
