# iOS

`hyperpane run --ios` and `hyperpane bundle --ios --out <dir>` build a fusor
application with `fusor build` and turn its output into an iOS app for the
simulator. `--manifest-path` names the application; `--dist` skips the build
and uses a directory fusor already wrote. There
is no Xcode project: the CLI assembles the bundle itself, and the simulator
installs and runs it unsigned.

## Declaring the app

An application declares its identity and what iOS needs to know about it in
its own `Cargo.toml`, which fusor ignores:

```toml
[package.metadata.hyperpane]
name = "Orders"
bundle-id = "com.example.orders"

[package.metadata.hyperpane.ios]
capabilities = ["push"]
url-schemes = ["orders"]

[package.metadata.hyperpane.ios.usage]
location = "Shows the stores near you."
```

| Key | Default | Becomes |
| --- | --- | --- |
| `name` | `Hyperpane` | The app's name: the bundle's directory name, `CFBundleName` and `CFBundleDisplayName`, and the window title on macOS. |
| `bundle-id` | `build.fusor.hyperpane` | `CFBundleIdentifier`. |
| `ios.capabilities` | none | The native capabilities the page calls, and their entitlements; see [capabilities.md](capabilities.md). |
| `ios.url-schemes` | none | `CFBundleURLTypes`: URLs with these schemes open the app. |
| `ios.usage` | none | One usage description per key, which iOS shows when it asks the person for access (table below). |

| `ios.usage` key | Info.plist key |
| --- | --- |
| `camera` | `NSCameraUsageDescription` |
| `microphone` | `NSMicrophoneUsageDescription` |
| `location` | `NSLocationWhenInUseUsageDescription` |
| `face-id` | `NSFaceIDUsageDescription` |
| `photo-library-add` | `NSPhotoLibraryAddUsageDescription` |

`--name` and `--bundle-id` override the declared values. An unknown key or
value stops the CLI with a `configuration` error that names it. `--dist` and
`--url` read no manifest, so with them only the flags and the defaults apply.

### Opening the app with a URL

For a scheme in `url-schemes`, such as `xcrun simctl openurl booted
orders://cart`, iOS asks the person to confirm and then:

- if the app is not running, launches it, and the page's first
  `hyperpane.call("app.launch")` returns `{ "url": "orders://cart" }`;
- if it is running, brings it forward and sends the page an `app.opened`
  event with `{ "url": "orders://cart" }`.

## Building the host

On iOS the host is a static library that exports the app's `main`, and the
CLI links it into each app's `hyperpane-host`. The library is built with:

```sh
IPHONEOS_DEPLOYMENT_TARGET=17.0 cargo rustc --release --locked -p hyperpane-shell --lib \
  --crate-type staticlib --target aarch64-apple-ios-sim -- --print native-static-libs
```

The frameworks and system libraries the link needs are the words of rustc's
`note: native-static-libs:` line, which the CLI keeps in a `.link` file beside
the library.

Release archives ship the library as
`hosts/aarch64-apple-ios-sim/libhyperpane_host.a` with
`libhyperpane_host.link`, and the CLI links that one. A CLI built from a
checkout builds the library from that checkout. One installed from crates.io
generates a crate in `~/.hyperpane/cache/<version>/aarch64-apple-ios-sim/`
that depends on the `hyperpane-shell` crate of its own version, builds it the
same way once, and keeps the two files there. `--host-binary <path>` replaces
all of these with a library you built: for iOS it names the `.a`, with its
link flags in the `.link` file beside it.

On macOS the host is an ordinary Rust program. On iOS its exported `main`
reads `hyperpane.json` and opens the publication, then calls
`UIApplicationMain` with its own app delegate, which gives every scene the
host's scene delegate. When the first window scene connects, the scene
delegate creates a `UIWindow` with a stock `UIViewController` as its root,
makes the window key and visible, and builds the web view into the
controller's view. If that fails, the host prints an `error` event and exits
with status 1.

### The link step

`bundle` and `run --ios` link the library into each app's executable with
`swiftc`, so that Swift sources can join the same link, and put the app's
entitlements into it:

```sh
xcrun --sdk iphonesimulator swiftc -target arm64-apple-ios17.0-simulator \
  libhyperpane_host.a <the words of the .link file> \
  -Xlinker -sectcreate -Xlinker __TEXT -Xlinker __entitlements -Xlinker entitlements.plist \
  -Xlinker -sectcreate -Xlinker __TEXT -Xlinker __ents_der -Xlinker entitlements.der \
  -o <name>.app/hyperpane-host
```

The simulator reads an app's entitlements from those two sections, which is
what Xcode writes for a simulator build; Apple documents neither.
`entitlements.der` comes from `derq query -f xml -i entitlements.plist -o
entitlements.der --raw`. After linking, the CLI checks with `otool -l` that both
sections are there. This step was last verified with Xcode 27.1; `hyperpane
doctor` checks that `swiftc` and `derq` are installed.

### Entitlements

| Entitlement | Value | When |
| --- | --- | --- |
| `application-identifier` | the bundle identifier | Always, as Xcode does for the simulator without a team. |
| `keychain-access-groups` | an array holding the bundle identifier | Always, likewise. |
| `aps-environment` | `development` | With the `push` capability. |

## The bundle

```text
<name>.app/
├── hyperpane-host     the host library, linked for aarch64-apple-ios-sim
├── Info.plist
├── PkgInfo            APPL????
├── hyperpane.json     the run configuration
└── publication/       a copy of the fusor publication, manifests included
```

`hyperpane.json` holds the host's run configuration. The publication path in
it is relative and resolves against the bundle; scripts given with `--script`
are stored inline, and `capabilities` are the declared ones:

```json
{
  "source": { "publication": "publication" },
  "name": "Consumer",
  "scripts": [],
  "capabilities": ["push"]
}
```

`bundle` and `run --ios` replace an existing `<name>.app` only if it contains
`hyperpane.json`, so a bundle hyperpane did not assemble is never removed.
`run --ios` assembles into `hyperpane/` in the system's temporary directory.

### Info.plist

| Key | Value | Why |
| --- | --- | --- |
| `CFBundleIdentifier` | `bundle-id` (above), default `build.fusor.hyperpane` | The app's identity. Installing an app with the same identifier replaces it; `simctl launch` and `terminate` address it. |
| `CFBundleExecutable` | `hyperpane-host` | The file iOS starts. |
| `CFBundleName`, `CFBundleDisplayName` | `name` (above), default `Hyperpane` | The name under the icon. |
| `CFBundlePackageType` | `APPL` | Marks the bundle as an application. |
| `CFBundleShortVersionString`, `CFBundleVersion` | `1.0`, `1` | Required version keys; fixed until there is a release process. |
| `LSRequiresIPhoneOS` | true | An iOS app. |
| `MinimumOSVersion` | `17.0` | The same release the host is compiled for. fusor states no oldest WebKit ([fusor#66](https://github.com/fusor-rs/fusor/issues/66)); only iOS 27 simulators are tested. |
| `UIDeviceFamily` | 1, 2 | iPhone and iPad. |
| `CFBundleSupportedPlatforms`, `DTPlatformName` | `iPhoneSimulator`, `iphonesimulator` | A simulator build. |
| `DTSDKName` | `iphonesimulator` and the SDK version from `xcrun --sdk iphonesimulator --show-sdk-version` | The SDK the bundle was assembled with. |
| `UILaunchScreen` | an empty dictionary | Without a launch screen iOS runs the app in a 320 by 480 point compatibility window. An empty one shows the system background and gives the app the whole screen. |
| `UIApplicationSceneManifest` | `UIApplicationSupportsMultipleScenes` false | Opts the app into the scene lifecycle, whose scene delegate creates the host's window; one scene at a time. |
| `CFBundleURLTypes` | one entry with `url-schemes`, when declared | URLs with these schemes open the app. |
| `NS…UsageDescription` | the `usage` strings, when declared | Why the app asks for access. |

## The simulator

`run --ios`:

1. builds the application with fusor and checks its output (base path `/`,
   manifest version);
2. builds the host library, assembles the bundle and links the host into it;
3. picks a simulator: the one named by `--simulator <name or UDID>`, otherwise a
   booted iPhone, otherwise the first iPhone of the newest iOS runtime;
4. boots it if needed and waits (`xcrun simctl bootstatus <udid> -b`);
5. installs the bundle (`simctl install`) and launches it with
   `simctl launch --console --terminate-running-process`;
6. shows the app's events until the app exits, and writes the host's JSON
   lines in [consumption.md](consumption.md) to standard output when it is not
   a terminal.

`simctl` prints `<bundle id>: <process id>` among those lines; it appears dimmed. With
`--timeout <seconds>`, the CLI terminates the app and fails if it has not
exited in time; the consumer test uses this. Without it, the CLI returns when
the app exits.

The simulator shares the Mac's loopback interface, but the host's loopback
listener for shared-memory publications runs inside the app, as it must on a
device.

The test application in `tests/consumer`, running in the iPhone Simulator:

<p align="center">
  <img src="ios-consumer.png" alt="The test application running in the iPhone Simulator" width="230">
</p>

## How the app feels

The host sets, on both platforms:

- link previews off, so a long press on a link does not open a preview;
- no tap highlight and no long-press callout, through an injected style sheet;
- reload on WebContent process termination (see
  [consumption.md](consumption.md)).

wry turns scroll bounce off on iOS, and gives the web view the system
background color, which is what the empty launch screen shows, so there is no
white flash before the first paint in dark mode.

### What your HTML must do

The host does not rewrite your page. For a page that uses the whole screen:

```html
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
```

and keep content out from under the status bar and the home indicator with the
safe-area insets:

```css
body {
  padding: max(1rem, env(safe-area-inset-top)) max(1rem, env(safe-area-inset-right))
    max(1rem, env(safe-area-inset-bottom)) max(1rem, env(safe-area-inset-left));
}
```

Also:

- build with base path `/` (no `base-path` in `[package.metadata.fusor]`);
- declare `history-fallback` for your routes, so a reload after iOS terminated
  the page returns to the same route;
- add `overscroll-behavior: none` on scrolling containers that should not
  bounce;
- use links rather than `window.open`, which does nothing on iOS.

## Milestone 2

Not built yet:

- device builds for `aarch64-apple-ios`, code signing, provisioning profiles,
  and entitlements on a device;
- a generated Xcode project and `xcodebuild`, for archives and TestFlight;
- a widget extension, which is how an iPhone app reaches HomeView;
- re-checking App Transport Security for the loopback origin on a device.
