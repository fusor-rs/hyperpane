//! Builds and runs the fusor application in `tests/consumer` through
//! `hyperpane run` and checks what the injected probe observed. `just consumer`
//! and `just consumer-ios` point `FUSOR_BIN` at the sibling fusor checkout.
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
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
/// What the probe writes to the pasteboard.
const CLIPBOARD: &str = "Copied by the consumer probe";
/// Where the test puts the simulator, as `simctl location` takes it.
const LOCATION: &str = "52.3676,4.9041";
/// The remedy of `settings.open`, a call of a capability the consumer does not
/// declare.
const UNDECLARED_SETTINGS: &str = "declare capabilities = [\"settings\"] in \
    [package.metadata.hyperpane.ios] and bundle the app again";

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

/// What `xcrun simctl <arguments>` writes to standard output, trimmed. Its
/// status is not checked: `simctl push` exits 211 (UNErrorDomain 2003)
/// without permission, yet delivers to the app in the foreground.
fn simctl(arguments: &[&str]) -> String {
    let output = Command::new("xcrun")
        .arg("simctl")
        .args(arguments)
        .output()
        .expect("xcrun runs");
    String::from_utf8(output.stdout)
        .expect("simctl writes UTF-8")
        .trim()
        .to_owned()
}

fn copy_to_pasteboard(text: &str) {
    let mut pbcopy = Command::new("xcrun")
        .args(["simctl", "pbcopy", "booted"])
        .stdin(Stdio::piped())
        .spawn()
        .expect("xcrun runs");
    let mut input = pbcopy.stdin.take().expect("standard input is piped");
    input
        .write_all(text.as_bytes())
        .expect("simctl reads its input");
    drop(input);
    assert!(pbcopy.wait().expect("simctl pbcopy runs").success());
}

/// What `device.info` should report in the booted simulator, read from the
/// simulator and from the Mac, whose time zone the simulator uses.
fn simulator_device() -> Value {
    let languages = simctl(&[
        "spawn",
        "booted",
        "defaults",
        "read",
        "-g",
        "AppleLanguages",
    ]);
    let languages: Vec<_> = languages.split('"').skip(1).step_by(2).collect();
    let zone = fs::read_link("/etc/localtime").expect("the Mac has a time zone");
    let zone = zone.to_str().expect("time zone names are UTF-8");
    let (_, zone) = zone
        .split_once("zoneinfo/")
        .expect("time zones live in zoneinfo");
    json!({
        "model": "iPhone",
        "systemName": "iOS",
        "systemVersion": simctl(&["getenv", "booted", "SIMULATOR_RUNTIME_VERSION"]),
        "idiom": "phone",
        "simulator": true,
        "appName": "Consumer",
        "appVersion": "1.0",
        "build": "1",
        "bundleId": BUNDLE_ID,
        "locale": simctl(&["spawn", "booted", "defaults", "read", "-g", "AppleLocale"]),
        "languages": languages,
        "timeZone": zone,
    })
}

/// The iPhone 18 Pro Max has Face ID, which a simulator may or may not have
/// enrolled.
fn assert_face_id(status: &Value) {
    let enrolled = json!({ "ok": { "available": true, "biometry": "faceID", "error": null } });
    let not_enrolled = json!({
        "ok": { "available": false, "biometry": "faceID", "error": "biometryNotEnrolled" },
    });
    assert!(*status == enrolled || *status == not_enrolled, "{status}");
}

/// Checks what both platforms report alike, and returns what the page
/// reported of its capabilities.
fn assert_consumer_ran(events: &[Value], device: &str, platform: &str) -> Value {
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
    report["capabilities"].clone()
}

#[test]
fn consumer_runs_in_a_macos_window() {
    let unavailable = |call: &str| {
        let remedy = format!("{call} is available on iOS for now");
        json!({ "kind": "capability", "remedy": remedy })
    };
    let events = run_consumer(&[], || {});
    let capabilities = assert_consumer_ran(&events, "Macintosh", "macos");
    assert_eq!(
        capabilities,
        json!({
            "push": unavailable("push.register"),
            "widget": unavailable("widget.update"),
            "device": unavailable("device.info"),
            "clipboard": unavailable("clipboard.write"),
            "keychain": unavailable("keychain.set"),
            "haptics": unavailable("haptics.impact"),
            "settings": unavailable("settings.open"),
            "location": unavailable("location.current"),
            "biometrics": {
                "status": unavailable("biometrics.status"),
                "authenticate": unavailable("biometrics.authenticate"),
            },
            "share": unavailable("share.show"),
            "photos": unavailable("photos.pick"),
            "files": unavailable("files.pick"),
            "webAuth": unavailable("webAuth.start"),
        })
    );
}

#[test]
fn consumer_runs_in_the_ios_simulator() {
    let mut pasteboard = String::new();
    let events = run_consumer(&["--ios"], || {
        pasteboard = simctl(&["pbpaste", "booted"]);
        simctl(&["push", "booted", BUNDLE_ID, PUSH_PAYLOAD]);
        simctl(&["privacy", "booted", "grant", "location", BUNDLE_ID]);
        simctl(&["location", "booted", "set", LOCATION]);
    });
    let written = simctl(&["pbpaste", "booted"]);
    // The probe writes the simulator's pasteboard, which Simulator.app may sync with the Mac's.
    copy_to_pasteboard(&pasteboard);
    simctl(&["location", "booted", "clear"]);
    let mut capabilities = assert_consumer_ran(&events, "iPhone", "ios");
    let biometrics = capabilities["biometrics"].as_object_mut().unwrap();
    assert_face_id(&biometrics.remove("status").unwrap());
    assert_eq!(
        capabilities,
        json!({
            "push": { "token_hex": true, "received": { "route": "/details" } },
            "widget": { "ok": null },
            "device": { "ok": simulator_device() },
            "clipboard": { "ok": { "text": CLIPBOARD } },
            "keychain": { "ok": ["first", "second", null] },
            "haptics": { "ok": [null, null, null] },
            "settings": { "kind": "capability", "remedy": UNDECLARED_SETTINGS },
            "location": { "ok": { "latitude": 52.3676, "longitude": 4.9041, "granted": true } },
            "biometrics": {
                "authenticate": {
                    "kind": "capability",
                    "remedy": "use the calls and arguments docs/capabilities.md lists under \
                        \"Biometrics\"",
                },
            },
            "share": {
                "kind": "capability",
                "remedy": "use the calls and arguments docs/capabilities.md lists under \"Share\"",
            },
            "photos": {
                "kind": "capability",
                "remedy": "use the calls and arguments docs/capabilities.md lists under \"Photos\"",
            },
            "files": {
                "kind": "capability",
                "remedy": "use Uniform Type Identifiers, such as public.item, public.image or \
                    com.adobe.pdf",
            },
            "webAuth": {
                "kind": "capability",
                "remedy": "use the calls and arguments docs/capabilities.md lists under \
                    \"Web authentication\"",
            },
        })
    );
    assert_eq!(written, CLIPBOARD);
    for (point, id) in EXTENSIONS {
        let extensions = simctl(&["spawn", "booted", "pluginkit", "-m", "-p", point, "-i", id]);
        assert!(extensions.contains(id), "{extensions}");
    }
}
