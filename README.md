<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/hyperpane-horizontal-dark.svg">
    <img src="assets/brand/hyperpane-horizontal.svg" alt="hyperpane" width="260">
  </picture>
</p>

# Build iPhone, iPad and Mac apps with HTML and Rust

Write your app with fusor: HTML templates for the interface, Rust for state and logic. hyperpane turns it into an iPhone, iPad and Mac app. No Swift, no Xcode project, and no change to the app.

hyperpane is an app host for [fusor](https://github.com/fusor-rs/fusor). fusor compiles your HTML and Rust into WebAssembly; hyperpane packages that output with a small native host that shows it in Apple's WKWebView, full screen on iOS and in a window on macOS. The same `dist/` that a web server would serve runs inside the app.

**In development · v0.1**: this is experimental software. Commands will change, and iOS runs in the Simulator only for now. See [status and known limitations](#status-and-known-limitations).

[Get started](#get-started) · [How it works](#how-it-works) · [Documentation](#documentation) · [Status](#status-and-known-limitations) · [Contributing](CONTRIBUTING.md)

<p align="center">
  <img src="assets/fusor-on-ipad-and-iphone.png" alt="fusor's own site, unmodified, running as an iPad app and an iPhone app with hyperpane" width="720">
</p>

## An app in one command

Any fusor application works as it is. In its directory:

```sh
hyperpane run --ios
```

hyperpane builds the application with fusor, assembles an iOS app around it, installs it in the iPhone Simulator, launches it and shows its events:

```text
▲ hyperpane 0.1.0 · iOS Simulator
○ Building my-app with fusor ...
✓ Built my-app in 4.2s
○ Building hyperpane-host for aarch64-apple-ios-sim ...
✓ Built hyperpane-host in 1.3s
○ Assembling My App.app ...
✓ Assembled My App.app in 7ms
○ Linking hyperpane-host for aarch64-apple-ios-sim ...
✓ Linked hyperpane-host in 531ms
○ Booting iPhone 18 Pro Max (iOS 27.0) ...
✓ Booted iPhone 18 Pro Max (iOS 27.0) in 94ms
○ Installing My App.app ...
✓ Installed My App.app in 673ms
✓ Launched My App on iPhone 18 Pro Max (iOS 27.0)
- App:      com.example.myapp
- UDID:     DE90369D-6D82-4464-84DD-BF06576BFFD4
✓ Loaded hyperpane://localhost/
```

`hyperpane run` without `--ios` opens the same app in a Mac window. The picture above is fusor's own site, built by `fusor build` and run this way on an iPad and an iPhone.

## Get started

hyperpane runs on Macs with Apple silicon. It needs Xcode 27 with an iOS 27 Simulator runtime and the fusor CLI; `hyperpane doctor` checks them and prints the command that fixes each missing one. No release is published yet; until the first one, install from a checkout.

### Install a binary release

The installer downloads the latest GitHub release, verifies its SHA-256 checksum and installs `hyperpane` in `~/.hyperpane/bin`, with the prebuilt Mac host and the iOS Simulator host library, which hyperpane links into each app, in `~/.hyperpane/hosts`. It needs no Rust toolchain:

```sh
curl -fsSL https://github.com/fusor-rs/hyperpane/releases/latest/download/install.sh | sh
export PATH="$HOME/.hyperpane/bin:$PATH"
```

Add the `export` line to your shell profile. To select a release, append `-s -- v0.1.0` to `sh`; `HYPERPANE_INSTALL` on the `sh` command chooses another directory.

### Install with Cargo

```sh
cargo install hyperpane-cli --locked
```

The first run for each platform installs the matching host, the `hyperpane-apple` crate at the same version, with Cargo into `~/.hyperpane/cache`. That needs the Rust target for it, such as `rustup target add aarch64-apple-ios-sim`.

### Install from a checkout

`cargo install --path crates/hyperpane-cli --locked` in this repository installs a CLI that builds its hosts from the checkout; see [CONTRIBUTING.md](CONTRIBUTING.md).

### Run your app

```sh
cd path/to/your-app
hyperpane run                         # build with fusor, show it in a macOS window
hyperpane run --ios --name "My App" --bundle-id com.example.myapp
hyperpane run --dist dist             # skip the build and show what fusor already wrote
hyperpane run --url http://127.0.0.1:4173/   # a running `fusor dev`
hyperpane run --ios --dev             # in the simulator from `fusor dev`, with edits shown live
hyperpane bundle --ios --out build    # assemble the app without launching it
hyperpane bundle --ios --device --ipa --out build   # a signed device app and its IPA
hyperpane doctor
```

`hyperpane run` finds the application's `Cargo.toml` the way Cargo does, or takes `--manifest-path`, runs `fusor build` on it and shows the directory fusor wrote. With `--ios` it installs the app in the iPhone 18 Pro Max simulator, booting it if needed, and shows the app's events until it exits; `--simulator <name or UDID>` picks another device. `FUSOR_BIN` selects a fusor CLI other than the one on `PATH`.

Your application must be built for the base path `/`, and its HTML should say how it uses the screen on iOS; see [the iOS guide](docs/ios.md).

### Upgrade

```sh
hyperpane upgrade
```

`upgrade` installs the latest release the way hyperpane was installed: with `install.sh` for a binary release, or with `cargo install` for a Cargo installation. It offers a release only once all of its files are published.

## How it works

- **Your app stays a fusor app.** hyperpane reads what `fusor build` publishes and adds nothing to it. The Rust compiles to WebAssembly exactly as for the web, so an app that runs in a browser runs in hyperpane.
- **One host, both platforms.** `hyperpane-host` shows the app in a WKWebView through the wry crate, from the same code on both platforms: in a window that tao opens on macOS, and on iOS as the root view of an app whose lifecycle the host owns with its own app and scene delegates.
- **Exact files, no server.** The host serves the app from a `hyperpane://localhost` scheme that only its own web view can reach: exact paths, the app's declared history fallback routes, and 404 for everything else.
- **Shared memory when the app needs it.** fusor's threaded worker pools need `SharedArrayBuffer`, which WebKit exposes only on an `http://` origin with the cross-origin isolation headers. For those apps the host serves from a small server on the device's own `127.0.0.1` instead.
- **Feels like an app.** No link previews, tap highlights or long-press callouts, and on iOS no bar of previous, next and Done above the keyboard; links to other sites open in the system browser; if iOS ends the page's process in the background, the host reloads the current route.
- **No Xcode project.** The CLI assembles the `.app` bundle itself, with its `Info.plist`, and installs and launches it with `xcrun simctl`.
- **A contract you can read.** Pages call the host and listen to it through `window.hyperpane`, starting with the URL that opened the app; the host writes one JSON line per event. When the CLI's standard output is not a terminal, it passes those lines on for scripts.

## Documentation

| Guide | Covers |
| --- | --- |
| [The host's contract](docs/consumption.md) | What the host reads from fusor's output, how it serves it, the loopback rule, the bridge and the JSON events |
| [iOS](docs/ios.md) | Declaring the app, the host library and its link step, the app bundle, every `Info.plist` key, the simulator flow, how the app feels, and what your HTML must do |
| [Capabilities](docs/capabilities.md) | Native features a page calls through the bridge: push notifications, a home-screen widget, the clipboard, haptics, the keychain, device and app info, Settings, location, biometrics, the share sheet, and photo and file pickers |
| [Contributing](CONTRIBUTING.md) | Setup, checks, the fusor checkout the tests use, and releasing |

## Status and known limitations

hyperpane is v0.1 and experimental. Until 1.0, each minor release may change the commands and the host's contract.

### Platform status

| Platform or capability | Status |
| --- | --- |
| macOS window | CI gate |
| iPhone Simulator | Consumer test before each release, Xcode 27.1 |
| iPad Simulator | Manual runs |
| iPhone and iPad devices | Bundles and IPAs, signed ad hoc and checked locally; signing with a team's identity and profile is not verified, and installing and TestFlight are not built yet |
| `fusor dev` in a window | macOS only |
| Threaded worker pools | Manual runs on macOS and in the iPhone Simulator |
| Push notifications | iPhone Simulator: token, foreground delivery and the service extension's registration in the consumer test; permission, banners, actions and opening a notification by hand; background notifications and images need a real APNs push, not verified yet ([capabilities](docs/capabilities.md)) |
| Widget | iPhone Simulator: registration and `widget.update` in the consumer test; the widget on the home screen by hand; not verified on devices or HomeView ([capabilities](docs/capabilities.md#widgets)) |
| Clipboard, haptics, keychain, device and app info | iPhone Simulator: every call in the consumer test; reading another app's text and feeling haptics on a device by hand ([capabilities](docs/capabilities.md)) |
| Opening Settings | iPhone Simulator, by hand |
| Location | iPhone Simulator: a granted position in the consumer test; the permission alert by hand |
| Biometrics | iPhone Simulator: Face ID status in the consumer test; authenticating by hand |
| Share sheet, photo picker, document picker | iPhone Simulator: refused arguments in the consumer test; showing them checked by hand, choosing in them not verified yet; iPad not verified |
| Mac Catalyst, visionOS | Not supported |

**Not supported yet:**

- Installing on a device and App Store delivery. The simulator bundle is unsigned.
- `window.open` on iOS: wry 0.57 handles new-window requests only on macOS. Links with `target="_blank"` work on both platforms.
- Capabilities on macOS: every capability call answers that it is available on iOS for now.
- A stated oldest iOS. hyperpane declares iOS 17.0 because fusor doesn't state the oldest WebKit it supports ([fusor#66](https://github.com/fusor-rs/fusor/issues/66)); only iOS 27 simulators are tested.

## How is this different from Tauri?

[Tauri](https://tauri.app) is a general framework for desktop and mobile apps with a web frontend and a Rust backend, built on the same tao and wry crates hyperpane uses. hyperpane does one thing: it runs what `fusor build` publishes, unchanged, with fusor's routing and worker rules built in, and assembles the iOS app itself instead of generating an Xcode project. Your application's logic stays in the fusor app.

## How is this different from Capacitor?

[Capacitor](https://capacitorjs.com) wraps a web app in native iOS and Android projects that you open and build in Xcode and Android Studio, with plugins written in Swift, Kotlin and JavaScript. hyperpane is a Rust host and CLI for fusor applications, with no native project to maintain, and it targets Apple platforms.

## Contributing

hyperpane is an open source project in early development. The [contributing guide](CONTRIBUTING.md) covers the setup, checks and workflow. The host lives in `crates/hyperpane-core` and `crates/hyperpane-apple`, its native iOS features in `crates/hyperpane-ios-std`, the `hyperpane` command in `crates/hyperpane-cli`, its iOS tooling in `crates/hyperpane-xcode`, the functions both use in `crates/hyperpane-utils`, and the test application in `tests/consumer`.

hyperpane is built with the help of AI tools, mainly Claude Code, under the same rules the project asks of contributors: see [Using AI tools](CONTRIBUTING.md#using-ai-tools).

## License

hyperpane is licensed under the [MIT License](LICENSE).
