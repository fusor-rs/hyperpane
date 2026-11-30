# iOS

`hyperpane run --ios` and `hyperpane bundle --ios --out <dir>` build a fusor
application with `fusor build` and turn its output into an iOS app for the
simulator; `bundle --ios --device` builds one for iPhones and iPads
([Devices](#devices)). `--manifest-path` names the application; `--dist` skips
the build and uses a directory fusor already wrote. There is no Xcode project:
the CLI assembles the bundle itself, and the simulator installs and runs it
unsigned.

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
icon = "icon.png"
launch-background = "#DF5036"
widget = { name = "Orders" }

[package.metadata.hyperpane.ios.usage]
location = "Shows the stores near you."

[package.metadata.hyperpane.ios.push]
background = true
service-extension = true
```

| Key | Default | Becomes |
| --- | --- | --- |
| `name` | `Hyperpane` | The app's name: the bundle's directory name, `CFBundleName` and `CFBundleDisplayName`, and the window title on macOS. |
| `bundle-id` | `build.fusor.hyperpane` | `CFBundleIdentifier`. |
| `ios.capabilities` | none | The native capabilities the page calls, and their entitlements; see [capabilities.md](capabilities.md). |
| `ios.url-schemes` | none | `CFBundleURLTypes`: URLs with these schemes open the app. |
| `ios.remote-origins` | none | Origins on the network whose pages the web view shows as the app's own ([Remote origins](#remote-origins)). |
| `ios.usage` | none | One usage description per key, which iOS shows when it asks the person for access (table below). The `location` and `biometrics` capabilities need theirs, and so does a remote origin on the local network. |
| `ios.icon` | none | The app icon: one 1024 by 1024 pixel PNG, relative to `Cargo.toml`. Without one, iOS shows a blank icon. |
| `ios.launch-background` | none | The color iOS shows while the app launches, written `#RRGGBB`. Without one, the launch screen shows the system background. |
| `ios.widget` | none | A home-screen widget whose gallery name is `name` and whose content the page writes ([Extensions](#extensions), [capabilities.md](capabilities.md#widgets)). |
| `ios.push` | none | Options of the `push` capability: background notifications, a notification service extension and notification categories ([capabilities.md](capabilities.md#push-notifications)). |

| `ios.usage` key | Info.plist key |
| --- | --- |
| `camera` | `NSCameraUsageDescription` |
| `microphone` | `NSMicrophoneUsageDescription` |
| `location` | `NSLocationWhenInUseUsageDescription`, which the `location` capability needs |
| `face-id` | `NSFaceIDUsageDescription`, which the `biometrics` capability needs |
| `photo-library-add` | `NSPhotoLibraryAddUsageDescription` |
| `local-network` | `NSLocalNetworkUsageDescription`, which a remote origin whose host ends in `.local` needs |

`--name` and `--bundle-id` override the declared values. An unknown key or
value stops the CLI with a `configuration` error that names it. `--dist` and
`--url` read no manifest, so with them only the flags and the defaults apply.

### Remote origins

An app can show pages that a server on the network serves, such as a device in
the home whose name differs per household:

```toml
[package.metadata.hyperpane.ios]
remote-origins = ["https://*.local"]

[package.metadata.hyperpane.ios.usage]
local-network = "Opens your station's pages."
```

Each entry is `https://` and a lowercase host, optionally followed by `:port`;
without one, only the default port matches, and `:443` is refused. A first
label of `*` matches exactly one label: `https://*.local` matches
`https://kitchen.local`, but neither `https://a.kitchen.local` nor
`https://kitchen.local:8443`. Only `https` origins can be declared. A pattern
that does not follow these rules stops the CLI with a `configuration` error, as
does a `.local` host without the `local-network` usage description: iOS asks
the person before the app reaches the local network.

Pages on a matching origin stay in the web view instead of opening in Safari,
get `window.hyperpane`, and may make the calls of the app's declared
capabilities, as the app's own pages do ([consumption.md](consumption.md)).
Every other origin still opens in Safari and gets no answer from the bridge.

The app always starts at its bundled page, which leads to the remote one; for
example it asks for the station's name once, keeps it in `localStorage`, and
calls `location.assign("https://" + name + ".local/")`. From there:

- the web view has no back gesture; `history.back()` or a link to
  `hyperpane://localhost/` returns to the bundled page;
- when iOS terminated the page's process, the host reloads the remote page;
- the next launch starts at the bundled page again.

The web view of an app that is not a browser has no service workers outside
App-Bound Domains, a fixed list of at most ten domains that a host name
differing per household cannot use: `navigator.serviceWorker` is undefined, so
a remote page must check for it before it registers one.

WebKit checks the server's certificate against the device's trust store: a
private certificate authority works once the person installs its root and
turns on full trust for it (Settings > General > About > Certificate Trust
Settings). If the certificate is not trusted, or the host does not answer, the
navigation fails and the bundled page stays ([consumption.md](consumption.md#navigation)).

In the simulator, `xcrun simctl keychain <udid> add-root-cert <root.pem>`
trusts a root fully, and a host on the Mac answers at its `.local` name
(`scutil --get LocalHostName`). `simctl` cannot remove a root it added; it is
a row of `tsettings` in the simulator's
`data/private/var/protected/trustd/private/TrustStore.sqlite3`.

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
IPHONEOS_DEPLOYMENT_TARGET=17.0 cargo rustc --release --locked -p hyperpane-apple --lib \
  --crate-type staticlib --target aarch64-apple-ios-sim -- --print native-static-libs
```

The frameworks and system libraries the link needs are the words of rustc's
`note: native-static-libs:` line, which the CLI keeps in a `.link` file beside
the library.

For devices the target is `aarch64-apple-ios`.

Release archives ship the simulator library as
`hosts/aarch64-apple-ios-sim/libhyperpane_host.a` with
`libhyperpane_host.link`, and the CLI links that one. A CLI built from a
checkout builds the library from that checkout. One installed from crates.io
generates a crate in `~/.hyperpane/cache/<version>/<target>/` that depends on
the `hyperpane-apple` crate of its own version, builds it the same way once,
and keeps the two files there; a CLI from a release archive does the same for
devices, whose library the archive does not ship. `--host-binary <path>`
replaces all of these with a library you built: for iOS it names the `.a`,
with its link flags in the `.link` file beside it.

### A host library of the app's own

An app that carries its remote origins itself, such as through a tunnel to a
server at home, builds its own host library: a static library that depends
on `hyperpane-apple` with `default-features = false`, which leaves out the
`main` the host exports, and exports its own `main` that calls
`hyperpane_apple::start_with` with its `RemoteProxy`. The app declares the
`proxy` capability ([capabilities.md](capabilities.md#proxy)) and is run with
`--host-binary`, the library's link flags beside it.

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
what Xcode writes for a simulator build; Apple documents neither. For a device,
the link uses `--sdk iphoneos` and `-target arm64-apple-ios17.0` and adds no
sections: a device reads entitlements from the code signature.
`entitlements.der` comes from `derq query -f xml -i entitlements.plist -o
entitlements.der --raw`. After linking, the CLI checks with `otool -l` that both
sections are there. This step was last verified with Xcode 27.1; `hyperpane
doctor` checks that `swiftc` and `derq` are installed.

### The icon and the launch background

When the app declares `ios.icon` or `ios.launch-background`, the CLI writes an
asset catalog with an `AppIcon` icon set and a `LaunchBackground` color, and
compiles it into the bundle:

```sh
xcrun actool --compile <name>.app --platform iphonesimulator \
  --minimum-deployment-target 17.0 --target-device iphone --target-device ipad \
  --app-icon AppIcon --output-partial-info-plist partial.plist Assets.xcassets
```

with `--platform iphoneos` for a device. actool writes `Assets.car` and two
small icon files into the bundle, and the `Info.plist` keys for the icon into
`partial.plist`, which the CLI merges into the bundle's `Info.plist` with
`/usr/libexec/PlistBuddy -c "Merge partial.plist"`. The CLI checks that
`partial.plist` declares `CFBundleIcons`. This step was last verified with
Xcode 27.1.

### Entitlements

| Entitlement | Value | When |
| --- | --- | --- |
| `application-identifier` | the bundle identifier | Always, as Xcode does for the simulator without a team. |
| `keychain-access-groups` | an array holding the bundle identifier | Always, likewise; the `keychain` capability keeps its items in this group. |
| `aps-environment` | `development` | With the `push` capability. |
| `com.apple.security.application-groups` | an array holding `group.` and the bundle identifier | With `ios.widget`, for the app and for its widget. |

The same entitlements go into a device bundle's signature. A device accepts
them only as the provisioning profile allows, which on a device means the team
prefix in `application-identifier` and `keychain-access-groups`; that is not
verified yet ([Devices](#devices)).

### Extensions

An app gets an app extension in `PlugIns/` for each of these declarations,
where `<name>` is the app's name:

| Declaration | Extension | Executable and Swift module | Source |
| --- | --- | --- | --- |
| `ios.widget` | `<name>Widget.appex`, a WidgetKit widget | `HyperpaneWidget` | `Widget.swift`, filled with the App Group |
| `service-extension = true` in `ios.push` | `<name>NotificationService.appex`, a notification service extension | `HyperpaneNotificationService` | `NotificationService.swift` |

```text
<name>Widget.appex/
├── HyperpaneWidget  the widget, compiled from Swift
└── Info.plist
```

The CLI compiles and links each extension's Swift source in one step:

```sh
xcrun --sdk iphonesimulator swiftc -target arm64-apple-ios17.0-simulator \
  -parse-as-library -application-extension -module-name HyperpaneWidget HyperpaneWidget.swift \
  -Xlinker -e -Xlinker _NSExtensionMain \
  <the two entitlement sections, as for the host> -o <name>Widget.appex/HyperpaneWidget
```

`-e _NSExtensionMain` starts the executable in ExtensionFoundation, as every
app extension starts; with only the template's `@main`, the widget traps at
launch. The widget's only entitlement is the App Group; the notification
service extension's is the app's keychain access group, where it reads the
key of sealed notifications. For a device the link adds no sections, and the
CLI signs each extension before the app.

| Info.plist key | Value |
| --- | --- |
| `CFBundleIdentifier` | the app's bundle identifier followed by `.widget` or `.notification-service` |
| `CFBundleExecutable` | the executable above |
| `CFBundleName`, `CFBundleDisplayName` | for the widget, the `name` in `ios.widget`, which the widget gallery shows; for the notification service extension, the app's name |
| `CFBundlePackageType` | `XPC!`, an app extension |
| `CFBundleShortVersionString`, `CFBundleVersion`, `MinimumOSVersion` | the app's |
| `NSExtension` | for the widget, `NSExtensionPointIdentifier` `com.apple.widgetkit-extension`; for the notification service extension, `NSExtensionPointIdentifier` `com.apple.usernotifications.service` and `NSExtensionPrincipalClass` `HyperpaneNotificationService.NotificationService` |

The host's link adds `Reload.swift`, with `-parse-as-library` so that swiftc
does not compile it as a script with a `main` of its own. It exports
`hyperpane_widget_reload`, which calls
`WidgetCenter.shared.reloadAllTimelines()`; the host looks it up with `dlsym`
when the page writes the widget, so that apps without a widget link without
it. These steps were last verified with Xcode 27.1 and Swift 6.4.

## The bundle

```text
<name>.app/
├── hyperpane-host            the host library, linked for aarch64-apple-ios-sim or aarch64-apple-ios
├── Info.plist
├── PkgInfo                   APPL????
├── PrivacyInfo.xcprivacy     the privacy manifest
├── hyperpane.json            the run configuration
├── publication/              a copy of the fusor publication, manifests included
├── Assets.car                with an icon or a launch background, and AppIcon*.png beside it
├── PlugIns/                  the widget and notification service extensions, when declared (Extensions, above)
├── embedded.mobileprovision  a device bundle with --profile
└── _CodeSignature/           a device bundle
```

`PrivacyInfo.xcprivacy` declares why the app calls the APIs that Apple
requires a reason for and that Rust's standard library calls: file timestamps
(`C617.1`, files inside the app's container) and the system boot time
(`35F9.1`, measuring elapsed time). The application's own data collection and
tracking are not declared.

`hyperpane.json` holds the host's run configuration. The publication path in
it is relative and resolves against the bundle; scripts given with `--script`
are stored inline, `capabilities` are the declared ones, and
`notification_categories` are the `categories` of `ios.push` and
`remote_origins` are `ios.remote-origins`:

```json
{
  "source": { "publication": "publication" },
  "name": "Consumer",
  "scripts": [],
  "capabilities": ["push"],
  "notification_categories": [],
  "remote_origins": []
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
| `CFBundleSupportedPlatforms`, `DTPlatformName` | `iPhoneSimulator`, `iphonesimulator`; `iPhoneOS`, `iphoneos` for a device | The platform the bundle was built for. |
| `DTSDKName`, `DTPlatformVersion` | the platform name and the SDK version, such as `iphoneos27.1`; the SDK version, from `xcrun --sdk <sdk> --show-sdk-version` | The SDK the bundle was assembled with, which App Store Connect checks. |
| `DTSDKBuild`, `DTPlatformBuild` | the SDK build, from `xcrun --sdk <sdk> --show-sdk-build-version` | Likewise. |
| `DTXcode`, `DTXcodeBuild` | Xcode's version as four digits, such as `2710` for 27.1, and its build, from `xcodebuild -version` | The Xcode the bundle was assembled with. |
| `UILaunchScreen` | an empty dictionary, or `UIColorName` `LaunchBackground` with `launch-background` | Without a launch screen iOS runs the app in a 320 by 480 point compatibility window. An empty one shows the system background and gives the app the whole screen. |
| `CFBundleIcons`, `CFBundleIcons~ipad` | from actool, with `icon` | The app icon in `Assets.car`. |
| `UIApplicationSceneManifest` | `UIApplicationSupportsMultipleScenes` false | Opts the app into the scene lifecycle, whose scene delegate creates the host's window; one scene at a time. |
| `CFBundleURLTypes` | one entry with `url-schemes`, when declared | URLs with these schemes open the app. |
| `UIBackgroundModes` | `remote-notification`, with `background = true` in `ios.push` | Notifications with `content-available` reach the app in the background. |
| `NS…UsageDescription` | the `usage` strings, when declared | Why the app asks for access. |

## Devices

```sh
hyperpane bundle --ios --device --out build
hyperpane bundle --ios --device --identity "Apple Development: …" --profile app.mobileprovision --ipa --out build
```

`--device` builds the host library for `aarch64-apple-ios`, links it for
devices, and signs the bundle with
`codesign --force --sign <identity> --entitlements <entitlements> <name>.app`,
after signing its extensions, if any, the same way with each extension's
entitlements.
`--identity` takes a code-signing identity by name or SHA-1 hash, as
`security find-identity -v -p codesigning` lists them; without it the bundle is
signed ad hoc (`-`), which seals it, so that `codesign --verify --deep --strict`
checks it, but no device installs it. `--profile` copies a provisioning
profile into the bundle as `embedded.mobileprovision` before signing. `--ipa`
also writes `<name>.ipa` beside the bundle: a zip archive holding
`Payload/<name>.app`, replacing only an archive hyperpane packaged.

Not built yet, because they need an Apple team and a device: installing and
launching on a device, an APNs token on a device, the extensions' own App IDs
and provisioning profiles, uploading to App Store Connect, and checking
that it accepts the `DT*` keys of a bundle Xcode did not build. `hyperpane
doctor` shows the code-signing identities it finds.

## The simulator

`run --ios`:

1. builds the application with fusor and checks its output (base path `/`,
   manifest version);
2. builds the host library, assembles the bundle and links the host into it;
3. picks a simulator: the one named by `--simulator <name or UDID>`, otherwise
   the iPhone 18 Pro Max of the newest iOS runtime that has one, otherwise a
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

### Development

`run --ios --dev` runs `fusor dev` on the application in place of
`fusor build` and waits for its first build. The bundle holds every
declaration but no publication: the app loads the address `fusor dev` serves,
`http://localhost:4173/` by default. That address is the app's origin, so its
pages get `window.hyperpane` and may make the calls of the app's declared
capabilities, as bundled pages do.

`fusor dev` rebuilds on every change to the application and patches the page
in place, or reloads it; its output appears among the app's events. It keeps
serving when the app exits, crashes or is force-closed, so opening the app
again from the Home Screen loads the current build; the events of an app
opened that way do not reach the CLI. Only Ctrl+C stops the CLI and
`fusor dev`, and `--timeout` does not apply. When `fusor dev` fails to start,
for example because port 4173 is in use, the CLI stops with its error.

When a development bundle starts and nothing answers at the server's address,
the app reports an `error` event and shows a page that says so, with Retry.
That page opens the server's address every two seconds and as soon as it
answers.

Only the simulator reaches that address, through the Mac's loopback, and
`bundle` has no `--dev`, so a development bundle is never built for a device.
The web view loads `http://localhost` without an App Transport Security
exception, so no bundle carries one.

## How the app feels

The host sets, on both platforms:

- link previews off, so a long press on a link does not open a preview;
- no tap highlight and no long-press callout, through an injected style sheet;
- reload on WebContent process termination (see
  [consumption.md](consumption.md)).

On iOS, the host also removes the form accessory bar, the previous, next and
Done buttons WebKit puts above the keyboard when a field has focus. No native
app shows that bar, and it is the clearest sign that a screen is a web page, so
the host removes it for every app, with no option to keep it, as it turns off
link previews. The keyboard is untouched: its predictions, autocorrection,
dictation and the edit menu's copy and paste work as in any app. The host
replaces the `inputAccessoryView` of WebKit's private `WKContentView` for the
whole app, as it starts; on an iOS whose WebKit has no such method, it reports
an `error` event and the bar shows.

With no Done button, the page decides how a person leaves a field: the
keyboard closes when the field loses focus, so blur it when the person sends,
taps outside or scrolls away, and name the return key with `enterkeyhint`
(`send`, `search`, `done`).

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

- installing on a device, entitlements on a device, and uploading to App Store
  Connect for TestFlight;
- re-checking App Transport Security for the loopback origin on a device.
