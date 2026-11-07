use crate::{Error, ErrorKind, host::url_origin};
use http::Request;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{cell::RefCell, mem, process};
use wry::WebView;

const LAUNCH_CALL: &str = "app.launch";
const OPENED_EVENT: &str = "app.opened";
const UNKNOWN_CALL_REMEDY: &str = "use a call that docs/consumption.md lists under \"The bridge\"";

/// What a page sends with `window.ipc.postMessage(JSON.stringify(message))`.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
enum PageMessage {
    /// A test harness's result. The host prints it and exits successfully.
    Report { report: Value },
    /// `hyperpane.call`; the host answers with a result carrying the same `id`.
    Call { id: u64, name: String },
    /// The page's first `hyperpane.on`: from now on it receives events.
    Listen,
}

/// What the host hands to `window.hyperpane.receive` in the page.
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
enum HostMessage {
    Result {
        id: u64,
        #[serde(flatten)]
        outcome: Outcome,
    },
    Event(Event),
}

#[derive(Serialize)]
#[serde(rename_all = "kebab-case")]
enum Outcome {
    Ok(Value),
    Error(Error),
}

#[derive(Serialize)]
struct Event {
    name: &'static str,
    data: Value,
}

/// What launched the app, which `app.launch` returns once.
#[derive(Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Launch {
    #[cfg_attr(
        not(target_os = "ios"),
        expect(dead_code, reason = "only iOS launches an app with a URL")
    )]
    Url(String),
}

/// What the bridge needs of the web view; the tests install one that records.
pub(crate) trait Page {
    fn evaluate_script(&self, script: &str) -> wry::Result<()>;
    fn reload(&self) -> wry::Result<()>;
}

impl Page for WebView {
    fn evaluate_script(&self, script: &str) -> wry::Result<()> {
        WebView::evaluate_script(self, script)
    }

    fn reload(&self) -> wry::Result<()> {
        WebView::reload(self)
    }
}

/// The page the host shows, and the events it has not received yet.
struct Bridge {
    page: Box<dyn Page>,
    origin: String,
    launch: Option<Launch>,
    listening: bool,
    queue: Vec<Event>,
}

thread_local! {
    /// The one owner of the web view. WebKit and UIKit call the host on the main thread.
    static BRIDGE: RefCell<Option<Bridge>> = const { RefCell::new(None) };
}

/// One line of the host's standard output; `docs/consumption.md` describes
/// each event.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "kebab-case")]
pub enum HostEvent {
    Ready {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        generation: Option<String>,
    },
    Report {
        report: Value,
    },
    Error(Error),
}

pub(crate) fn emit(event: &HostEvent) {
    println!(
        "{}",
        serde_json::to_string(event).expect("host events contain only JSON-compatible values")
    );
}

/// Hands the page served from `origin` to the bridge.
pub(crate) fn attach(page: Box<dyn Page>, origin: String, launch: Option<Launch>) {
    BRIDGE.set(Some(Bridge {
        page,
        origin,
        launch,
        listening: false,
        queue: Vec::new(),
    }));
}

fn with_bridge<T>(action: impl FnOnce(&mut Bridge) -> T) -> T {
    BRIDGE.with_borrow_mut(|bridge| {
        action(bridge.as_mut().expect(
            "the host attaches the page before its web view or its scene can call the bridge",
        ))
    })
}

pub(crate) fn receive(request: &Request<String>) {
    if let Err(error) = with_bridge(|bridge| bridge.receive(request)) {
        emit(&HostEvent::Error(error));
    }
}

/// Sends `app.opened` for a URL that opened the running app.
#[cfg_attr(
    not(any(target_os = "ios", test)),
    expect(dead_code, reason = "only iOS opens an app with a URL")
)]
pub(crate) fn opened(url: &str) {
    with_bridge(|bridge| {
        bridge.send(Event {
            name: OPENED_EVENT,
            data: json!({ "url": url }),
        });
    });
}

/// A new document replaced the page; it receives events once it listens.
pub(crate) fn load_started() {
    with_bridge(|bridge| bridge.listening = false);
}

/// Reloads after WebKit terminated the page's process, which iOS does to
/// background apps; the history fallback brings back the current route.
pub(crate) fn terminated() {
    with_bridge(|bridge| {
        bridge.listening = false;
        if let Err(error) = bridge.page.reload() {
            emit(&HostEvent::Error(Error::new(
                ErrorKind::WebView,
                format!("cannot reload the page: {error}"),
                "restart the app",
            )));
        }
    });
}

impl Bridge {
    /// Refuses messages from frames of other origins, such as a third-party iframe.
    fn receive(&mut self, request: &Request<String>) -> Result<(), Error> {
        let uri = request.uri().to_string();
        let origin = url_origin(&uri);
        if origin != self.origin {
            return Err(Error::new(
                ErrorKind::WebView,
                format!(
                    "refused a message from {origin}, which is not the app's origin {}",
                    self.origin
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
            PageMessage::Call { id, name } => {
                let outcome = self.call(&name);
                self.evaluate(&HostMessage::Result { id, outcome });
            }
            PageMessage::Listen => {
                self.listening = true;
                for event in mem::take(&mut self.queue) {
                    self.evaluate(&HostMessage::Event(event));
                }
            }
        }
        Ok(())
    }

    fn call(&mut self, name: &str) -> Outcome {
        if name == LAUNCH_CALL {
            return Outcome::Ok(json!(self.launch.take()));
        }
        Outcome::Error(Error::new(
            ErrorKind::Capability,
            format!("the host has no call named {name:?}"),
            UNKNOWN_CALL_REMEDY,
        ))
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
    use super::{Page, attach, load_started, opened, receive, with_bridge};
    use crate::{Error, ErrorKind};
    use http::Request;
    use std::{cell::RefCell, rc::Rc};

    const ORIGIN: &str = "hyperpane://localhost";

    /// Records the scripts the bridge evaluates in the page.
    #[derive(Clone, Default)]
    struct Recording(Rc<RefCell<Vec<String>>>);

    impl Page for Recording {
        fn evaluate_script(&self, script: &str) -> wry::Result<()> {
            self.0.borrow_mut().push(script.to_owned());
            Ok(())
        }

        fn reload(&self) -> wry::Result<()> {
            Ok(())
        }
    }

    fn attach_recording() -> Recording {
        let recording = Recording::default();
        attach(Box::new(recording.clone()), ORIGIN.to_owned(), None);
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
    fn messages_from_other_origins_are_refused() {
        let call = r#"{"type":"call","id":1,"name":"app.launch","args":{}}"#;
        let recording = attach_recording();
        let refused = with_bridge(|bridge| bridge.receive(&message("https://evil.example/", call)));
        assert_eq!(
            refused,
            Err(Error::new(
                ErrorKind::WebView,
                "refused a message from https://evil.example, \
                    which is not the app's origin hyperpane://localhost",
                "post messages to the host only from the app's own pages",
            ))
        );
        assert!(recording.0.borrow().is_empty());
        let accepted =
            with_bridge(|bridge| bridge.receive(&message("hyperpane://localhost/x", call)));
        assert_eq!(accepted, Ok(()));
        assert_eq!(
            *recording.0.borrow(),
            [r#"window.hyperpane.receive({"type":"result","id":1,"ok":null})"#]
        );
    }
}
