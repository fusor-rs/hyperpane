//! Builds and runs the fusor application in `tests/consumer` through
//! `hyperpane run` and checks what the injected probe observed. `just consumer`
//! and `just consumer-ios` point `FUSOR_BIN` at the sibling fusor checkout.
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader},
    process::{Command, Stdio},
};

const MANIFEST: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/consumer/Cargo.toml"
);
const DIST: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/consumer/dist");
const PROBE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/consumer/probe.js");
const PUSH_PAYLOAD: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/consumer/push.json"
);
const BUNDLE_ID: &str = "build.fusor.hyperpane.consumer";
/// The extension points and identifiers of the consumer's extensions.
const EXTENSIONS: [(&str, &str); 2] = [
    (
        "com.apple.widgetkit-extension",
        "build.fusor.hyperpane.consumer.widget",
    ),
    (
        "com.apple.usernotifications.service",
        "build.fusor.hyperpane.consumer.notification-service",
    ),
];
const TIMEOUT_SECONDS: &str = "180";

/// Runs the consumer and returns the host's events. `on_ready` runs once, on
/// the first `ready` event, while the app is running.
fn run_consumer(platform_arguments: &[&str], mut on_ready: impl FnMut()) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_hyperpane"))
        .args([
            "run",
            "--manifest-path",
            MANIFEST,
            "--script",
            PROBE,
            "--timeout",
            TIMEOUT_SECONDS,
        ])
        .args(platform_arguments)
        .stdout(Stdio::piped())
        .spawn()
        .expect("hyperpane starts");
    let stdout = child.stdout.take().expect("standard output is piped");
    let mut events: Vec<Value> = Vec::new();
    for line in BufReader::new(stdout).lines() {
        let line = line.expect("hyperpane writes UTF-8 lines");
        println!("{line}");
        if !line.starts_with('{') {
            continue;
        }
        let event: Value = serde_json::from_str(&line).expect("host events are JSON");
        let first_ready =
            event["event"] == "ready" && !events.iter().any(|seen| seen["event"] == "ready");
        events.push(event);
        if first_ready {
            on_ready();
        }
    }
    let status = child.wait().expect("hyperpane runs to completion");
    assert!(
        status.success(),
        "hyperpane run failed; its output is above"
    );
    events
}

fn push_to_consumer() {
    // Exits 211 (UNErrorDomain 2003) without permission, yet delivers to the app in the foreground.
    Command::new("xcrun")
        .args(["simctl", "push", "booted", BUNDLE_ID, PUSH_PAYLOAD])
        .status()
        .expect("xcrun runs");
}

/// The extensions of the booted simulator for extension `point` with
/// identifier `id`.
fn registered_extensions(point: &str, id: &str) -> String {
    let listing = Command::new("xcrun")
        .args(["simctl", "spawn", "booted", "pluginkit", "-m"])
        .args(["-p", point, "-i", id])
        .output()
        .expect("xcrun runs");
    String::from_utf8(listing.stdout).expect("pluginkit writes UTF-8")
}

fn assert_consumer_ran(
    events: &[Value],
    device: &str,
    platform: &str,
    push: &Value,
    widget: &Value,
) {
    let manifest: Value =
        serde_json::from_slice(&fs::read(format!("{DIST}/.fusor-output.json")).unwrap()).unwrap();
    let event = |name: &str| {
        events
            .iter()
            .find(|event| event["event"] == name)
            .unwrap_or_else(|| panic!("no {name} event in {events:?}"))
    };
    assert_eq!(event("ready")["generation"], manifest["generation"]);
    let report = &event("report")["report"];
    assert_eq!(report["errors"], json!([]));
    assert_eq!(report["href"], "hyperpane://localhost/");
    assert_eq!(report["isSecureContext"], true);
    assert_eq!(report["wasm"], "object");
    assert_eq!(report["appRoot"], true);
    assert_eq!(report["sharedArrayBuffer"], "undefined");
    assert_eq!(
        report["signal"],
        json!({
            "before": { "text": "Clicks: 0", "pressed": "false" },
            "after": { "text": "Clicks: 1", "pressed": "true" },
        })
    );
    assert_eq!(report["worker"], "Worker answered 42");
    assert_eq!(
        report["fetch"],
        json!({ "app": "Fetched: hello from the publication", "status": 200, "missing": 404 })
    );
    assert_eq!(
        report["history"],
        json!({ "path": "/details", "page": "Details", "added": 1 })
    );
    assert_eq!(
        report["reload"],
        json!({ "path": "/details", "page": "Details" })
    );
    assert_eq!(
        report["bridge"],
        json!({ "launch": null, "unknown": { "kind": "capability" }, "platform": platform })
    );
    assert_eq!(&report["push"], push);
    assert_eq!(&report["widget"], widget);
    let errors: Vec<_> = events
        .iter()
        .filter(|event| event["event"] == "error")
        .collect();
    assert_eq!(
        errors,
        [&json!({
            "event": "error",
            "kind": "web-view",
            "message": "refused a message from about:srcdoc, \
                which is not the app's origin hyperpane://localhost",
            "remedy": "post messages to the host only from the app's own pages",
        })]
    );
    let user_agent = report["userAgent"].as_str().unwrap();
    assert!(user_agent.contains(device), "{user_agent}");
}

#[test]
fn consumer_runs_in_a_macos_window() {
    let push = json!({
        "kind": "capability",
        "remedy": "push.register is available on iOS for now",
    });
    let widget = json!({
        "kind": "capability",
        "remedy": "widget.update is available on iOS for now",
    });
    let events = run_consumer(&[], || {});
    assert_consumer_ran(&events, "Macintosh", "macos", &push, &widget);
}

#[test]
fn consumer_runs_in_the_ios_simulator() {
    let push = json!({ "token_hex": true, "received": { "route": "/details" } });
    let events = run_consumer(&["--ios"], push_to_consumer);
    assert_consumer_ran(&events, "iPhone", "ios", &push, &json!({ "ok": null }));
    for (point, id) in EXTENSIONS {
        let extensions = registered_extensions(point, id);
        assert!(extensions.contains(id), "{extensions}");
    }
}
