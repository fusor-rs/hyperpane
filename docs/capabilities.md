# Capabilities

A capability is native functionality a page reaches through the bridge
([consumption.md](consumption.md)). An application declares the capabilities it
uses in its `Cargo.toml`:

```toml
[package.metadata.hyperpane.ios]
capabilities = ["push"]
```

Declaring one gives the app what it needs from iOS, such as an entitlement,
and lets the page make the capability's calls. Calls to a capability the app
does not declare fail with an error of kind `capability` whose remedy names
`ios.capabilities`. An unknown name in `ios.capabilities` stops the CLI with a
`configuration` error that lists the known ones.

Capabilities are available on iOS only for now: on macOS every capability call
fails with an error of kind `capability` whose remedy says so.

## Push notifications

Declared as `push`. Notifications from APNs and scheduled by the app, and the
app's badge.

| Call | Arguments | Result |
| --- | --- | --- |
| `push.requestPermission` | `{ alert, badge, sound }`, booleans, each `false` when left out | `{ granted }`, once the person answers iOS's alert; later calls answer at once |
| `push.register` | none | `{ token }`: the APNs device token as lowercase hexadecimal, for the app's server |
| `push.setBadge` | `{ count }` | `null`; `0` removes the badge |
| `push.schedule` | `{ title, body, seconds, data }`: `seconds` above 0, `data` an optional JSON object | `null`; the notification shows `seconds` later, with `data` as its `userInfo` |

| Event | Data | When |
| --- | --- | --- |
| `push.received` | `{ userInfo }`: the notification's payload, such as `{ "aps": { … }, "route": "/details" }` | A notification arrives while the app is in the foreground. With permission, iOS also shows it as a banner and in Notification Center. |
| `push.opened` | `{ action, userInfo }` | The person opens a notification while the app runs. `action` is `com.apple.UNNotificationDefaultActionIdentifier` for a tap. |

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

**Entitlement.** `aps-environment` set to `development`. In the simulator the
CLI links it into the executable ([ios.md](ios.md)); APNs then gives the app a
token.

**In the simulator.**

- `push.register` returns a token.
- `xcrun simctl push booted <bundle id> payload.json` delivers a payload to an
  app in the foreground, which receives `push.received`, even without
  permission. Without permission `simctl push` exits with status 211
  (`UNErrorDomain` 2003) after delivering it.
- iOS shows the permission alert, and showing banners, tapping a notification
  (`push.opened`, or `app.launch` after a cold launch) and the badge need
  permission. Granting it takes a tap in Simulator.app; `simctl privacy` has
  no notifications service.
- `push.schedule` schedules the notification; iOS shows it only with
  permission.

Not supported: silent pushes and background delivery (`UIBackgroundModes`), a
notification service extension, notification categories and actions, and
notifications on macOS.
