# Capabilities

A capability is native functionality a page reaches through the bridge
([consumption.md](consumption.md)). An application declares the capabilities it
uses in its `Cargo.toml`:

```toml
[package.metadata.hyperpane.ios]
capabilities = ["push"]
```

The widget is declared by its own table instead, `widget = { name = "…" }`
([Widgets](#widgets)).

Declaring one gives the app what it needs from iOS, such as an entitlement,
and lets the page make the capability's calls. A capability that asks the
person for access needs the usage description iOS shows them, in
`[package.metadata.hyperpane.ios.usage]` ([ios.md](ios.md#declaring-the-app));
without it the CLI stops with a `configuration` error that names the key.
Calls to a capability the app does not declare fail with an error of kind
`capability` whose remedy names the declaration. An unknown name in
`ios.capabilities`, `widget` included, stops the CLI with a `configuration`
error whose remedy shows how each capability is declared.

Capabilities are available on iOS only for now: on macOS every capability call
fails with an error of kind `capability` whose remedy says so.

| Capability | Declared as | Calls |
| --- | --- | --- |
| [Push notifications](#push-notifications) | `push` | `push.*` |
| [Widgets](#widgets) | `widget = { name = "…" }` | `widget.*` |
| [Clipboard](#clipboard) | `clipboard` | `clipboard.*` |
| [Haptics](#haptics) | `haptics` | `haptics.*` |
| [Keychain](#keychain) | `keychain` | `keychain.*` |
| [Device and app](#device-and-app) | `device` | `device.*` |
| [Settings](#settings) | `settings` | `settings.*` |
| [Location](#location) | `location`, with the `location` usage description | `location.*` |
| [Biometrics](#biometrics) | `biometrics`, with the `face-id` usage description | `biometrics.*` |
| [Share](#share) | `share` | `share.*` |
| [Photos](#photos) | `photos` | `photos.*` |
| [Files](#files) | `files` | `files.*` |
| [Web authentication](#web-authentication) | `web-auth` | `webAuth.*` |
| [Proxy](#proxy) | `proxy`, with a host library that runs one | `proxy.*` |
| [Signing key](#signing-key) | `signing-key`, with the `face-id` usage description | `signingKey.*` |
| [Trust](#trust) | `trust` | `trust.*` |

## Push notifications

Declared as `push`. Notifications from APNs and scheduled by the app, their
actions, and the app's badge; with the options below, background
notifications and images in notifications.

| Call | Arguments | Result |
| --- | --- | --- |
| `push.requestPermission` | `{ alert, badge, sound }`, booleans, each `false` when left out | `{ granted }`, once the person answers iOS's alert; later calls answer at once |
| `push.register` | none | `{ token }`: the APNs device token as lowercase hexadecimal, for the app's server |
| `push.sealingKey` | none | `{ key }`: the 32-byte key the service extension opens sealed notifications with, in base64, for the app's server ([Sealed notifications](#sealed-notifications)) |
| `push.setBadge` | `{ count }` | `null`; `0` removes the badge |
| `push.schedule` | `{ title, body, seconds, data }`: `seconds` above 0, `data` an optional JSON object | `null`; the notification shows `seconds` later, with `data` as its `userInfo` |

| Event | Data | When |
| --- | --- | --- |
| `push.received` | `{ userInfo }`: the notification's payload, such as `{ "aps": { … }, "route": "/details" }` | A notification arrives while the app is in the foreground. With permission, iOS also shows it as a banner and in Notification Center. |
| `push.opened` | `{ action, userInfo, text }` | The person responds to a notification. `action` is `com.apple.UNNotificationDefaultActionIdentifier` for a tap, or the `id` of the action they chose ([Actions](#actions)); `text` is what they typed for an action with `input`, and absent otherwise. |
| `push.background` | `{ userInfo }` | A notification with `content-available` arrives, in an app that declares `background` ([Background notifications](#background-notifications)). |

When opening a notification launches the app, the page gets it from its
first `app.launch` call, `{ "notification": { "action": …, "userInfo": … } }`,
instead of a `push.opened` event.

```js
if (window.hyperpane) {
  hyperpane.on('push.received', ({ userInfo }) => showRoute(userInfo.route));
  hyperpane.on('push.opened', ({ userInfo }) => navigate(userInfo.route));
  const { granted } = await hyperpane.call('push.requestPermission', { alert: true, badge: true });
  const { token } = await hyperpane.call('push.register');
  sendToServer(token);
}
```

**Options.** `[package.metadata.hyperpane.ios.push]` configures the
capability; it needs `push` in `capabilities`, or the CLI stops with a
`configuration` error.

```toml
[package.metadata.hyperpane.ios]
capabilities = ["push"]

[package.metadata.hyperpane.ios.push]
background = true
service-extension = true
categories = [
  { id = "message", actions = [
    { id = "reply", title = "Reply", input = { button = "Send", placeholder = "Message" } },
    { id = "open", title = "Open", foreground = true },
    { id = "delete", title = "Delete", destructive = true },
  ] },
]
```

| Key | Default | Effect |
| --- | --- | --- |
| `background` | `false` | `UIBackgroundModes` holds `remote-notification`, so that notifications with `content-available` reach the app ([Background notifications](#background-notifications)). |
| `service-extension` | `false` | A notification service extension that attaches images ([Images in notifications](#images-in-notifications)). |
| `categories` | none | Notification categories and their actions ([Actions](#actions)). |

**Entitlement.** `aps-environment` set to `development`. In the simulator the
CLI links it into the executable ([ios.md](ios.md)); APNs then gives the app a
token.

### Actions

Each category has an `id` and a list of `actions`. iOS offers a category's
actions when the person long-presses or expands a notification whose
`aps.category` is that `id`, such as
`{"aps":{"alert":"New message","category":"message"}}`. The host registers
the categories with iOS when the app launches.

| Action key | Default | Effect |
| --- | --- | --- |
| `id` | required | The `action` of `push.opened`. |
| `title` | required | The button's title. |
| `foreground` | `false` | Brings the app to the foreground. Without it, iOS hands the response to the app in the background. |
| `destructive` | `false` | Shows the action as destructive. |
| `input` | none | `{ button, placeholder }`: the action asks for a text reply in a field with this placeholder, sent with a button titled `button`; `push.opened` carries it as `text`. |

An action without `foreground` leaves the app where it is. In the
foreground, the page receives `push.opened` at once. If the app is suspended
in the background, the event reaches the page when WebKit runs it again,
usually when the app returns to the foreground. If the app is not running,
iOS launches it in the background without a page, and the response waits in
the host until the person opens the app; if iOS ends the app before that, the
response is lost. Give `foreground = true` to actions the page must not miss.

### Background notifications

With `background = true`, a notification whose `aps` holds
`"content-available": 1`, sent with the APNs headers `apns-push-type:
background` and `apns-priority: 5`, reaches the app even with no alert:

```json
{"aps":{"content-available":1},"orders":3}
```

The host sends the page `push.background` with the payload and calls iOS's
completion handler at once, reporting new data, or a failure for a payload
that is not JSON: the page cannot ask iOS for time to work in the
background. When the event reaches the page:

- in the foreground, at once;
- suspended in the background, when WebKit runs the page again, usually when
  the app returns to the foreground;
- not running, iOS launches the app in the background without a page, and
  the event waits in the host until the person opens the app. If iOS ends the
  app first, the event is lost.

So a background notification tells the page that something changed by the
time it next runs; it does not run the page's code in the background. iOS
throttles these notifications (Apple advises no more than two or three an
hour) and does not deliver them to an app the person force-quit. Keep what the
page must not miss on the app's server, which the page asks when it runs.

### Images in notifications

With `service-extension = true`, the CLI adds a notification service
extension to the app ([ios.md](ios.md#extensions)). For a notification whose
`aps` holds `"mutable-content": 1` and whose payload holds `image`, the URL of
a PNG, JPEG or GIF image, the extension downloads the image and attaches it
before iOS shows the notification:

```json
{"aps":{"alert":{"title":"Shipped","body":"Order 1042 is on its way"},"mutable-content":1},"image":"https://example.com/parcel.jpg"}
```

Without `image`, when the download fails, or when it outlasts the time iOS
gives the extension (about 30 seconds), the notification shows as it came.
App Transport Security allows only `https` URLs for domain names. On a device
the extension needs its own App ID and provisioning profile, which hyperpane
does not embed yet ([ios.md](ios.md#devices)).

### Sealed notifications

With `service-extension = true`, the extension also opens a payload's
`sealed` text, so that the words of a notification pass through Apple
encrypted. `push.sealingKey` makes the key once, with `SecRandomCopyBytes`,
and keeps it in the keychain, readable after the phone's first unlock and
never synced or moved to another device; later calls answer the same key.
The app's server seals JSON `{ "title": …, "body": … }` with AES-256-GCM
under the key, with a random 12-byte nonce, and sends the nonce, the
ciphertext and the 16-byte tag, in that order and in base64, as `sealed`:

```json
{"aps":{"alert":{"body":"A reminder"},"mutable-content":1},"sealed":"…"}
```

The extension replaces the notification's title and body with those it
opens, and leaves either as it came when the sealed JSON has none. When it
cannot open `sealed`, or the payload has none, the notification shows the
`alert` it came with, so a server sends one that says nothing private. The
key is the generic password whose service is `hyperpane.push` and whose
account is `sealing-key`, in the app's keychain access group, which the
extension shares ([ios.md](ios.md#extensions)).

### In the simulator

- `push.register` returns a token.
- `xcrun simctl push booted <bundle id> payload.json` delivers a payload to an
  app in the foreground, which receives `push.received`, even without
  permission. Without permission `simctl push` exits with status 211
  (`UNErrorDomain` 2003) after delivering it.
- `simctl push` adds the notification to the notification center directly. It
  runs neither the service extension nor UIKit's background delivery, even
  for a payload with `mutable-content` or `content-available`, and refuses a
  payload with only `content-available` ("Notification has no user visible
  content"), so a sealed notification shows its `alert`. Those need a real
  APNs push: on a Mac with Apple silicon, the
  simulator's token from `push.register` works with APNs' development server,
  `api.sandbox.push.apple.com`, which needs an APNs key from an Apple
  developer team.
- The CLI installs the service extension with the app; `xcrun simctl spawn
  booted pluginkit -m -p com.apple.usernotifications.service -i <bundle
  id>.notification-service` lists it.
- iOS shows the permission alert, and showing banners, tapping a notification
  or one of its actions (`push.opened`, or `app.launch` after a cold launch)
  and the badge need permission. Granting it takes a tap in Simulator.app;
  `simctl privacy` has no notifications service.
- `push.schedule` schedules the notification; iOS shows it only with
  permission.

Not supported: notification content extensions (custom notification
interfaces), communication notifications, attachments other than one image,
and notifications on macOS.

## Widgets

Declared as `widget = { name = "Orders" }`. A `systemSmall` WidgetKit widget,
named `name` in the widget gallery, that shows a title and a body the page
writes.

```toml
[package.metadata.hyperpane.ios]
widget = { name = "Orders" }
```

| Call | Arguments | Result |
| --- | --- | --- |
| `widget.update` | `{ title, body }`, strings | `null`, once the document is stored and WidgetKit is asked to reload the widget |
| `widget.clear` | none | `null`; the widget shows its name again |

Until the page calls `widget.update`, the widget shows its name. Its
background is set with `containerBackground`, which lets the system remove it
where it shows widgets without one.

```js
if (window.hyperpane) {
  await hyperpane.call('widget.update', { title: 'Order 1042', body: 'Out for delivery' });
}
```

**How it works.** The page's document goes, as JSON, into the defaults of the
App Group `group.<bundle id>` under the key `hyperpane.widget`, where the
widget reads it; without the App Group's entitlement, `widget.update` and
`widget.clear` fail with an error of kind `capability`. The host then calls
`WidgetCenter.shared.reloadAllTimelines()` through a Swift function the CLI
links into the app, because WidgetKit has no Objective-C interface. The widget
itself is an app extension the CLI compiles from Swift
([ios.md](ios.md#extensions)).

**Entitlement.** `com.apple.security.application-groups` holding
`group.<bundle id>`, for the app and for the widget.

**In the simulator.**

- The CLI installs the widget with the app; `xcrun simctl spawn booted
  pluginkit -m -p com.apple.widgetkit-extension -i <bundle id>.widget` lists
  it.
- `widget.update` stores the document, which `xcrun simctl
  get_app_container booted <bundle id> groups` locates: it is in
  `Library/Preferences/group.<bundle id>.plist` of that container.
- Adding the widget to the home screen and seeing it change take a long press
  and taps in Simulator.app.

On a device the widget needs its own App ID and provisioning profile with the
App Group, which hyperpane does not embed yet ([ios.md](ios.md#devices)).

Not supported: other widget families, configurable and interactive widgets,
Live Activities, and widgets on macOS.

## Clipboard

Declared as `clipboard`. Text on the system pasteboard, which every app
shares.

| Call | Arguments | Result |
| --- | --- | --- |
| `clipboard.read` | none | `{ text }`: the pasteboard's text, or `null` when it holds none |
| `clipboard.write` | `{ text }` | `null`, once the pasteboard holds `text` |

Reading what another app put on the pasteboard needs the person's consent:
iOS asks them to allow pasting, and `clipboard.read` answers `null` while it
asks. Reading what the app wrote needs none, and neither does pasting into a
text field of the page with the keyboard's Paste.

**In the simulator.** `clipboard.write` writes the simulator's pasteboard,
which `xcrun simctl pbpaste booted` prints. Text from `xcrun simctl pbcopy
booted` came from another source, so reading it shows iOS's prompt and
answers `null`.

## Haptics

Declared as `haptics`. Taps and buzzes of the Taptic Engine.

| Call | Arguments | Result |
| --- | --- | --- |
| `haptics.impact` | `{ style }`: `light`, `medium` (when left out), `heavy`, `soft` or `rigid` | `null` |
| `haptics.notification` | `{ type }`: `success`, `warning` or `error` | `null` |
| `haptics.selection` | none | `null` |

Devices without a Taptic Engine, such as iPads, and the simulator answer the
same and play nothing, as does an iPhone whose System Haptics are off in
Settings.

## Keychain

Declared as `keychain`. Strings the keychain keeps encrypted, for secrets such
as a session token.

| Call | Arguments | Result |
| --- | --- | --- |
| `keychain.get` | `{ key }` | `{ value }`: the string stored for `key`, or `null` |
| `keychain.set` | `{ key, value }`, strings | `null`; `value` replaces what `key` held |
| `keychain.delete` | `{ key }` | `null`, also when nothing was stored for `key` |

Each key is a generic password item whose service is `hyperpane` and whose
account is the key, in the app's keychain access group: the
`keychain-access-groups` entitlement every hyperpane app has
([ios.md](ios.md#entitlements)), so other apps cannot read it. iOS's default
protection applies: the items are readable while the device is unlocked, are
not synced through iCloud Keychain, and move to a new device only with an
encrypted backup. iOS does not promise to delete them with the app, so a
reinstalled app may find them. A failure answers an error of kind
`capability` whose message holds the keychain's `OSStatus`.

**In the simulator.** The keychain works; the consumer test stores, replaces,
reads and deletes an item.

## Device and app

Declared as `device`.

| Call | Arguments | Result |
| --- | --- | --- |
| `device.info` | none | the object below |

| Field | Value |
| --- | --- |
| `model` | `iPhone` or `iPad`, UIKit's name for the kind of device |
| `systemName`, `systemVersion` | such as `iOS` and `27.0` |
| `idiom` | `phone` or `pad`, as UIKit reports the interface, otherwise `other` |
| `simulator` | `true` in the iOS Simulator |
| `appName`, `appVersion`, `build`, `bundleId` | the bundle's `CFBundleDisplayName`, `CFBundleShortVersionString`, `CFBundleVersion` and `CFBundleIdentifier` |
| `locale` | the person's region format, such as `en_US` |
| `languages` | the person's preferred languages, such as `["en-US"]` |
| `timeZone` | the device's time zone, such as `America/New_York` |

Not provided: the model identifier, such as `iPhone17,2`, the device's name,
which iOS reports to apps only as `iPhone` or `iPad`, and identifiers of the
device.

## Settings

Declared as `settings`.

| Call | Arguments | Result |
| --- | --- | --- |
| `settings.open` | none | `{ opened }`: whether iOS opened the app's page in the Settings app |

The app's page lists the permissions it asked for, such as notifications, so
a page can send the person there after they declined one. Opening Settings
sends the app to the background, so the page may receive the answer only when
the person returns.

## Location

Declared as `location`, with a `location` usage description, which iOS shows
when it asks the person:

```toml
[package.metadata.hyperpane.ios]
capabilities = ["location"]

[package.metadata.hyperpane.ios.usage]
location = "Shows the stores near you."
```

| Call | Arguments | Result |
| --- | --- | --- |
| `location.requestPermission` | none | `{ granted }`: whether the app may use the location while it is in use, once the person answers iOS's alert; later calls answer at once |
| `location.current` | none | `{ latitude, longitude, accuracy, altitude, altitudeAccuracy, timestamp }`, once iOS has a position |

`accuracy` and `altitudeAccuracy` are in meters; `altitude` and
`altitudeAccuracy` are `null` when iOS does not know the altitude;
`timestamp` is in milliseconds since 1970, as `Date` takes it. Without the
person's permission `location.current` fails with an error of kind
`capability`, as it does when iOS cannot find a position; if the person
declined, `settings.open` shows them where to allow it. The host asks only for
the location while the app is in use, and only for one position at a time:
there is no tracking and no background location.

**In the simulator.** `xcrun simctl privacy booted grant location <bundle
id>` grants the permission without the alert, also while the app runs, and
`xcrun simctl location booted set <latitude>,<longitude>` sets the position
that `location.current` returns. Answering the alert takes a tap.

## Biometrics

Declared as `biometrics`, with a `face-id` usage description, which iOS shows
the first time the app uses Face ID:

```toml
[package.metadata.hyperpane.ios]
capabilities = ["biometrics"]

[package.metadata.hyperpane.ios.usage]
face-id = "Unlocks your saved cards."
```

| Call | Arguments | Result |
| --- | --- | --- |
| `biometrics.status` | none | `{ available, biometry, error }` |
| `biometrics.authenticate` | `{ reason }`: why the app asks, shown with Touch ID; an empty one fails with an error of kind `capability` | `{ authenticated, error, message }`, once the person has looked or touched, or cancelled |

`biometry` is `faceID`, `touchID`, `opticID` or `none`. `available` says
whether the app can authenticate now; when it cannot, `error` says why, such
as `biometryNotEnrolled`, `biometryLockout` or `passcodeNotSet`, and is `null`
otherwise. A failed authentication answers `authenticated: false` with
`error`, such as `userCancel`, `userFallback` or `authenticationFailed`, and
iOS's `message`; the names follow `LAError.h`, and an error it does not list
is `failed`. Only biometrics authenticate: after failed attempts iOS offers
a fallback button that answers `userFallback`, and the page decides what
comes next, such as its own password.

**In the simulator.** The iPhone 18 Pro Max simulator reports `faceID`. Face
ID starts not enrolled; Simulator.app's Features > Face ID menu enrolls it
and answers the prompt with a matching or non-matching face.

## Share

Declared as `share`. iOS's share sheet, which sends text or a link to other
apps, or copies it.

| Call | Arguments | Result |
| --- | --- | --- |
| `share.show` | `{ text, url }`, strings, at least one of them | `{ completed, activity }`, once the person closes the sheet |

`completed` is whether the person shared, and `activity` the identifier of
the activity they chose, such as `com.apple.UIKit.activity.CopyToPasteboard`,
or `null`. On an iPad the host shows the sheet as a popover in the middle of
the screen, which is not verified on an iPad yet.

## Photos

Declared as `photos`. Images the person picks from their photo library with
iOS's photo picker, which runs outside the app: the app sees only the images
picked, and needs no permission or usage description.

| Call | Arguments | Result |
| --- | --- | --- |
| `photos.pick` | `{ limit }`: how many images the person may pick, `1` when left out, `0` for any number, at most 255 | `{ files }`, once the person is done; empty when they cancel |

Each file is `{ name, type, data }`: the name iOS suggests for the image, or
`null`; the MIME type, such as `image/jpeg`, or `null` when iOS
does not know it; and the bytes in base64. Photos taken as HEIC arrive as
JPEG, which every browser engine decodes. The page makes a `Blob` or a
`data:` URL of it:

```js
const { files } = await hyperpane.call('photos.pick', { limit: 3 });
const images = files.map(({ type, data }) => `data:${type};base64,${data}`);
```

**Why base64.** The bytes travel in the bridge's JSON, so they reach the page
on either origin the host serves from ([consumption.md](consumption.md)),
need no second path in the host's one asset responder, and stay valid after
the page reloads. Base64 makes them a third larger, and a picked image is
held in memory whole on both sides; large photos take a moment to arrive.

## Files

Declared as `files`. Files the person picks with iOS's document picker, from
the device, iCloud Drive or other file providers.

| Call | Arguments | Result |
| --- | --- | --- |
| `files.pick` | `{ types, multiple }`: Uniform Type Identifiers of the files to offer, `["public.item"]` (any file) when left out; `multiple`, `false` when left out | `{ files }`, once the person is done; empty when they cancel |

Each file is `{ name, type, data }` as for [photos](#photos), with the file's
name and its MIME type from its extension. Types are identifiers such as
`public.image`, `public.plain-text` or `com.adobe.pdf`; an unknown one fails
with an error of kind `capability`. The picker copies the files into the app,
so the page gets their contents without access to the originals.

**In the simulator.** The share sheet, the photo picker and the document
picker show, and choosing in them takes taps; the simulator's photo library
has sample photos.

## Web authentication

Declared as `web-auth`. Signing in on a web page, such as with a passkey, in
iOS's web authentication sheet, `ASWebAuthenticationSession`, which ends when
the page redirects to a callback URL with the app's chosen scheme.

| Call | Arguments | Result |
| --- | --- | --- |
| `webAuth.start` | `{ url, callbackScheme }`: the `https` URL to open, and the scheme of the callback URL that ends the sign-in | `{ url }`: the callback URL, once the page redirects to it |

```js
const { url } = await hyperpane.call('webAuth.start', {
  url: 'https://kitchen.local/sign-in?return=station-auth://done',
  callbackScheme: 'station-auth',
});
const code = new URL(url).searchParams.get('code');
```

The sheet shows over the app's window. It is not ephemeral: it shares
Safari's cookies, so the person's passkeys and saved sign-ins work and a
sign-in lasts across sessions, and it trusts the certificates Safari trusts,
such as a private certificate authority the person installed
([ios.md](ios.md#remote-origins)). In exchange iOS first asks the person
whether the app may use the site to sign in.

When the person cancels, in iOS's alert or in the sheet, the call rejects
with an error of kind `cancelled`, the message `the person cancelled the
sign-in` and the remedy `call webAuth.start again when the person wants to
sign in`. It rejects with kind `capability` for a `url` that is not `https`,
while another `webAuth.start` waits, and when iOS ends the session with
another error, whose description the message holds. Each call answers once.
The callback scheme needs no entry in `url-schemes`: the sheet catches the
redirect itself.

**In the simulator.** The sheet and iOS's alert show; answering them takes
taps in Simulator.app.

## Proxy

Declared as `proxy`. A proxy that the app's own host library runs on the
device's loopback for the app's remote origins, such as a tunnel to a server
at home ([ios.md](ios.md#a-host-library-of-the-apps-own)). The web view's
connections to every remote origin's domain go through it, as HTTP `CONNECT`,
with a user name and password made at each launch, so other apps on the
device cannot use it; TLS passes through it untouched. Its calls are the
host library's own: `proxy.<name>` with any arguments reaches the library's
`RemoteProxy::call` as `<name>`, and answers what it answers.

The host sets the proxy on the default website data store, matching the
domain of each remote origin (`https://*.local` matches `local`), before the
web view exists. When the app returns to the foreground, it asks the library
to listen again, as iOS may have reclaimed the socket of a suspended app, and
points the web view at the new port if it moved.

Without a host library that runs a proxy, every `proxy.*` call answers an
error of kind `capability`.

**In the simulator.** The web view's connections to a `.local` origin go
through the proxy, also after the app was suspended and resumed.

## Signing key

Declared as `signing-key`, with the `face-id` usage description. A P-256 key
in the Secure Enclave for the calling page's origin, usable only on this
device and only after the faces or fingers enrolled when it was made: one
added later invalidates it.

| Call | Arguments | Result |
| --- | --- | --- |
| `signingKey.publicKey` | none | `{ publicKey }`: the key's public half in ANSI X9.63 form (`04 ‖ X ‖ Y`), in base64; the key is made the first time |
| `signingKey.sign` | `{ data, reason }`, strings | `{ signature }`: an ECDSA signature with SHA-256, DER-encoded, in base64, after Face ID or Touch ID shows `reason` |
| `signingKey.delete` | none | `null`, also when there was no key |

Each origin has its own key, and what is signed is
`hyperpane-signing-key\n<origin>\n<data>`, with the origin of the page that
asked, so a signature asked by one origin is never valid for another, as
WebAuthn binds its signatures to their origin. A failure, such as the person
cancelling, answers an error of kind `capability`.

**In the simulator.** The simulator has no Secure Enclave, so the key is a
keychain key under the same access control.

## Trust

Declared as `trust`. Has the web view trust a server of one of the app's
remote origins by a certificate the page names, such as the root of a
server at home that no public authority signs, with no profile installed
in Settings.

| Call | Arguments | Result |
| --- | --- | --- |
| `trust.pin` | `{ origin, fingerprint }`: an origin written as `location.origin` writes it, such as `https://kitchen.local`, and the certificate's SHA-256 in hexadecimal, with or without colons | `null` |

The host keeps each origin's pin in the app's standard user defaults, across
launches, and a new pin for an origin replaces the one before. When a server
of an origin the app shows as its own (a remote origin, or the development
server of `run --ios --dev`) that has a pin sends, in its chain, the
certificate whose SHA-256 is the pin, the host evaluates the chain, with the
server's name, against that certificate alone, and the web view trusts the
server when that passes. Every other server is trusted as the system
decides, so a certificate the system trusts still opens. The server must
send the pinned certificate in its chain, a root included: a certificate it
leaves out is never found.

The web view asks for each load: navigations, subresources, `fetch`,
WebSocket connections, and audio and video. A pinned origin reached through
the [proxy](#proxy) is trusted alike, as TLS passes through the proxy
untouched.

A fingerprint that is not 64 hexadecimal digits answers an error of kind
`capability`.

**In the simulator.** A simulator that never trusted the server's root opens
its pages, their images, `fetch`, WebSocket, audio and video once the root is
pinned, and refuses them without the pin, or when the server leaves the root
out of its chain.
