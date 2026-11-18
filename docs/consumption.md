# What the host consumes and produces

`hyperpane-host` shows one fusor publication, the directory `fusor build`
writes, or one development server. This page is its contract: what it reads
from the publication, how it serves it, what a page can say to it, and what it
prints.

## The publication

The host reads `.fusor-output.json` and checks it before opening a window:

| Field | Use |
| --- | --- |
| `version` | Must be `1`. Anything else stops the host with a `publication` error. |
| `generation` | Reported in each `ready` event, so a harness can tell which build is running. |
| `base_path` | Must be `/`: the host serves the publication at the root of its origin. Otherwise the host stops; remove `base-path` from `[package.metadata.fusor]` and build again. |
| `history_fallback` | Route prefixes that serve `index.html` (below). Missing means none. |

Other fields are ignored. When `.fusor-worker-headers.json` exists, which fusor
writes for applications with shared-memory worker pools, the host serves from
the loopback origin instead of the custom scheme.

## Serving

By default the page's origin is `hyperpane://localhost`, a custom URL scheme
that only this web view can reach. For each request:

1. Methods other than `GET` and `HEAD` get 405.
2. The path is percent-decoded. A path with a `..` segment, a backslash, a null
   byte, invalid UTF-8 or a segment starting with `.` gets 404, so the output
   manifests are never served.
3. An existing file is served with status 200. A directory serves its
   `index.html`.
4. Otherwise, a request whose `Accept` header contains `text/html`, for a path
   outside `__fusor/` with no `.` in any segment, under a declared
   `history_fallback` prefix (`/` covers every path; `/details` covers
   `/details` and `/details/…`), gets the root `index.html` with status 200.
5. Everything else is 404. A missing script or Wasm file is never answered with
   `index.html`.

Content types follow fusor's own development server:

| Extension | Content type |
| --- | --- |
| `html` | `text/html; charset=utf-8` |
| `js`, `mjs` | `text/javascript; charset=utf-8` |
| `css` | `text/css; charset=utf-8` |
| `wasm` | `application/wasm` |
| `json`, `map` | `application/json` |
| `txt` | `text/plain; charset=utf-8` |
| `md` | `text/markdown; charset=utf-8` |
| `svg` | `image/svg+xml` |
| `png` | `image/png` |
| `jpg`, `jpeg` | `image/jpeg` |
| `webp` | `image/webp` |
| `ico` | `image/x-icon` |
| `woff` | `font/woff` |
| `woff2` | `font/woff2` |
| anything else | `application/octet-stream` |

fusor does not document this table yet
([fusor#67](https://github.com/fusor-rs/fusor/issues/67)).

### The loopback rule

WebKit exposes `SharedArrayBuffer`, which fusor's worker pools need, only on an
HTTP origin that sends the cross-origin isolation headers. On the custom
scheme it is undefined on both platforms, even where iOS reports
`crossOriginIsolated` as true, so a check must look at `SharedArrayBuffer`
itself.

For a publication with `.fusor-worker-headers.json`, the host therefore listens
on `127.0.0.1` at a port the system chooses, inside the host process, and loads
`http://127.0.0.1:<port>/`. The same rules as above apply, every response also
carries

```text
Cross-Origin-Opener-Policy: same-origin
Cross-Origin-Embedder-Policy: require-corp
```

and every connection closes after one response. The listener lives as long as
the host. In the iOS Simulator no App Transport Security exception was needed
for this origin.

### Development servers

`hyperpane-host --url <address>` (`hyperpane run --url` in the CLI, macOS only)
loads a running server such as `fusor dev` instead of a publication. On iOS,
`hyperpane run --ios --dev` starts `fusor dev` and builds an app that loads it
in the simulator ([ios.md](ios.md#development)). The server's origin is the
app's origin and serves the pages; the rest of this page still applies. When
nothing accepts a connection at the server's host and port as the host starts,
it prints an `error` event and loads, in place of the server, a page that
names the address and opens it once it answers; that page reports `ready`
with the URL `about:blank`.

## Inside the page

Before the page's own scripts, the host injects, in order:

1. the bridge's runtime, which defines `window.hyperpane` (below);
2. a style sheet on the root that turns off the tap highlight and the
   long-press callout (`-webkit-tap-highlight-color: transparent`,
   `-webkit-touch-callout: none`);
3. a click handler that turns a link with `target="_blank"`, when the page has
   not handled the click itself, into a navigation of the current page;
4. each script passed with `--script`, in the order given.

These go into the top frame only.

### Navigation

A navigation to the app's origins, or to a non-web URL such as `about:` or
`blob:`, stays in the web view. The app's origins are the one the host serves
and, on iOS, the remote origins the app declares in `ios.remote-origins`
([ios.md](ios.md#remote-origins)). A navigation to an `http` or `https` URL on
any other origin, including a server redirect to one, is cancelled and the URL
opens in the system browser, Safari on iOS. The rule applies to every frame,
iframes included. On macOS, `window.open` follows the same rule for other
origins and does nothing for the app's origins; on iOS it does nothing.

A navigation that fails, such as one to a host that does not answer or whose
certificate the device does not trust, leaves the current page in place, and
the host reports nothing. A page can check first with
`fetch(url, { mode: 'no-cors' })`, which rejects in those cases.

### The bridge

A page calls the host and listens to it through `window.hyperpane`, which
[hyperpane.d.ts](hyperpane.d.ts) declares. In a browser, such as `fusor dev`
or a web deployment, `window.hyperpane` is undefined, so an application checks
for it and keeps working on the web:

```js
if (window.hyperpane) {
  hyperpane.call('app.launch').then((launch) => launch && show(launch.url));
  const off = hyperpane.on('app.opened', ({ url }) => show(url));
}
```

`hyperpane.call(name, args)` returns a promise of the call's result, or
rejects with the host's error shape, `{ kind, message, remedy }`.
`hyperpane.on(name, handler)` calls `handler` with each event's data and
returns a function that removes it.

Underneath, the page posts JSON messages with
`window.ipc.postMessage(JSON.stringify(message))`, and the host answers by
evaluating `window.hyperpane.receive(message)` in the page:

```json
{"type":"call","id":7,"name":"app.launch","args":{}}
{"type":"result","id":7,"ok":{"url":"orders://cold"}}
{"type":"result","id":8,"error":{"kind":"capability","message":"…","remedy":"…"}}
{"type":"listen","events":["app.opened"]}
{"type":"event","name":"app.opened","data":{"url":"orders://warm"}}
```

| Page message | Fields | Effect |
| --- | --- | --- |
| `call` | `id`, `name`, `args` | The host answers with a `result` carrying the same `id`, and either `ok` or `error`. |
| `listen` | `events`: the names the page listens to first | Sent once per page, on its first `hyperpane.on`. From then on the page receives every event. |
| `report` | `report`: any JSON value | The host prints a `report` event and exits with status 0. Test harnesses use it to hand back what they observed. |

Events that arrive before the page listens wait in the host and reach the page,
in order, when it sends `listen`, including events from before the host shows
any page, such as a notification response to an app that iOS launched in the
background. Each new document listens again: a load, a reload, or the reload
after WebKit terminated the page's process.
Navigations inside the page, such as fusor's router, keep listening.

The host injects its scripts into every page the web view shows, so pages of
declared remote origins get `window.hyperpane` too. It accepts messages only
from frames whose URL is on one of the app's origins. A message from any other
frame, such as an `about:srcdoc` or third-party iframe, is refused with an
`error` event of kind `web-view` that names the frame's origin, and gets no
answer; wry drops messages from `blob:` and
`data:` frames before they reach the host. A message of no known shape gets an
`error` event too and is otherwise ignored.

| Call or event | Data | Where |
| --- | --- | --- |
| `app.launch` (call) | `{ "url": "…" }` when a URL launched the app, `{ "notification": { "action": "…", "userInfo": {…} } }` when a notification did, with `text` for a text reply ([capabilities.md](capabilities.md#push-notifications)), otherwise `null`; `null` on every later call | iOS; always `null` on macOS |
| `app.opened` (event) | `{ "url": "…" }`, a URL that opened the running app | iOS |

What launched the app is pulled with `app.launch`, not pushed as an event:
fusor starts its WebAssembly asynchronously, and the page asks once it is
ready. URLs reach an app only for the schemes it declares; see
[ios.md](ios.md).

Calls named `<capability>.<call>`, such as `push.register`, belong to a
capability the app declares; [capabilities.md](capabilities.md) lists them
with their events. Such a call fails with an error of kind `capability` when:

- the app does not declare the capability; the remedy names its declaration
  in `[package.metadata.hyperpane.ios]`;
- the host runs on macOS, where the remedy says the call "is available on iOS
  for now";
- the capability refuses it, such as a call with invalid arguments or one
  that iOS answers with an error.

Any other name fails with an error of kind `capability` too.

## The host's output

Standard output carries one JSON object per line, one per event, and nothing
else:

| `event` | Fields | When |
| --- | --- | --- |
| `ready` | `url`; `generation` for a publication | A page finished loading, including after a reload. |
| `report` | `report` | The page posted a report. The host exits next. |
| `error` | `kind`, `message`, `remedy` | Something failed. Before the window opens, the host then exits with status 1. |

```text
{"event":"ready","url":"hyperpane://localhost/","generation":"g-1792285523955963000-65780"}
{"event":"report","report":{"worker":"Worker answered 42"}}
{"event":"error","kind":"publication","message":"the application was built for base path /docs/, but the host serves it at /","remedy":"remove `base-path` from [package.metadata.fusor] in Cargo.toml and run `fusor build` again"}
```

`kind` is one of `configuration`, `publication`, `host`, `web-view`,
`capability`, `cancelled`, `loopback`, `toolchain`, `simulator`, `bundle` and
`upgrade`. `capability` is the kind of a refused bridge call (above), which
the page receives as the rejection of `hyperpane.call`; the host prints it as
an event only when it cannot read a notification's payload. `cancelled`
rejects a call whose sheet the person cancelled
([capabilities.md](capabilities.md#web-authentication)) and is never printed.
Standard error carries diagnostics for people, such as a failed loopback
request, and is not part of the contract.

The host exits with status 0 when its window closes (macOS) or after a report,
and 1 when it cannot start.

If WebKit terminates the page's process, which iOS does to apps in the
background, the host reloads the current URL and prints `ready` again. The
route comes back through the history fallback; state held only in the page
does not.

## Run configuration

The host takes one configuration: where the pages come from, a name, and the
scripts to inject. On macOS it comes from the command line:

```text
hyperpane-host [--name <name>] [--script <file>]... (<directory> | --url <address>)
```

An iOS app receives no arguments, so there it comes from `hyperpane.json` next
to the executable, which the CLI writes; see [ios.md](ios.md).
