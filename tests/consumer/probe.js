// Injected by the consumer harness. Exercises the page, reloads once at the
// route it navigated to, then posts everything it observed to the host.
(() => {
  if (window.top !== window) return;
  const SAVED = 'hyperpane-probe';
  const PUSHED = 'hyperpane-probe-push';
  const CLIPBOARD = 'Copied by the consumer probe';
  const IOS = /iPhone|iPad/.test(navigator.userAgent);
  const DEADLINE_MS = 15000;
  const errors = [];
  for (const level of ['error', 'warn']) {
    const original = console[level].bind(console);
    console[level] = (...args) => {
      errors.push(`${level}: ${args.map(String).join(' ')}`);
      original(...args);
    };
  }
  window.addEventListener('error', (event) => errors.push(`error event: ${event.message}`));
  window.addEventListener('unhandledrejection', (event) =>
    errors.push(`unhandled rejection: ${String(event.reason)}`));
  // The test pushes on the first ready line, which may reach the first document.
  hyperpane.on('push.received', ({ userInfo }) =>
    sessionStorage.setItem(PUSHED, JSON.stringify(userInfo)));

  const text = (selector) => document.querySelector(selector)?.textContent ?? null;
  const settled = async (read, done) => {
    const deadline = performance.now() + DEADLINE_MS;
    for (;;) {
      const value = read();
      if (done(value) || performance.now() > deadline) return value;
      await new Promise((resolve) => setTimeout(resolve, 50));
    }
  };
  const hydrated = () => settled(() => text('#clicks'), (value) => value !== 'Clicks: ');
  const loaded = (selector) => settled(() => text(selector), (value) => !value?.endsWith('pending'));
  const button = () => document.querySelector('#clicks');
  const status = (path) => fetch(path).then((response) => response.status, String);

  const exercise = async () => {
    const environment = {
      href: location.href,
      isSecureContext: window.isSecureContext,
      userAgent: navigator.userAgent,
      wasm: typeof WebAssembly,
      crossOriginIsolated: self.crossOriginIsolated,
      sharedArrayBuffer: typeof SharedArrayBuffer,
    };
    const before = { text: await hydrated(), pressed: button().getAttribute('aria-pressed') };
    button().click();
    const clicked = await settled(() => text('#clicks'), (value) => value !== before.text);
    const lengthBefore = history.length;
    const pageBefore = text('#page');
    document.querySelector('#details').click();
    const page = await settled(() => text('#page'), (value) => value !== pageBefore);
    return {
      ...environment,
      appRoot: document.querySelector('[data-fusor-version]') !== null,
      signal: {
        before,
        after: { text: clicked, pressed: button().getAttribute('aria-pressed') },
      },
      worker: await loaded('#worker'),
      fetch: {
        app: await loaded('#fetch'),
        status: await status('/greeting.txt'),
        missing: await status('/missing.js'),
      },
      history: { path: location.pathname, page, added: history.length - lengthBefore },
    };
  };

  // wry defines window.ipc in the top frame only; a subframe posts to WebKit's handler directly.
  const foreignCall = () => new Promise((resolve) => {
    const frame = document.createElement('iframe');
    frame.srcdoc = `<script>window.webkit.messageHandlers.ipc.postMessage(
      '{"type":"call","id":1,"name":"app.launch","args":{}}')<\/script>`;
    frame.addEventListener('load', resolve, { once: true });
    document.body.append(frame);
  });
  const bridge = async () => {
    await foreignCall();
    return {
      launch: await hyperpane.call('app.launch'),
      unknown: await hyperpane.call('consumer.unknown')
        .then((ok) => ({ ok }), (error) => ({ kind: error.kind })),
      platform: IOS ? 'ios' : 'macos',
    };
  };

  const push = async () => {
    try {
      const { token } = await hyperpane.call('push.register');
      const pushed = await settled(() => sessionStorage.getItem(PUSHED), (value) => value !== null);
      const received = JSON.parse(pushed);
      return {
        token_hex: /^[0-9a-f]+$/.test(token),
        received: received && { route: received.route },
      };
    } catch (error) {
      return { kind: error.kind, remedy: error.remedy };
    }
  };

  const settle = (call) =>
    call.then((ok) => ({ ok }), (error) => ({ kind: error.kind, remedy: error.remedy }));
  const keychain = async () => {
    const value = async () => (await hyperpane.call('keychain.get', { key: 'probe' })).value;
    await hyperpane.call('keychain.set', { key: 'probe', value: 'first' });
    const first = await value();
    await hyperpane.call('keychain.set', { key: 'probe', value: 'second' });
    const second = await value();
    await hyperpane.call('keychain.delete', { key: 'probe' });
    return [first, second, await value()];
  };
  // The test grants location while the page runs; until then location.current is refused.
  const position = async () => {
    const deadline = performance.now() + DEADLINE_MS;
    for (;;) {
      try {
        return await hyperpane.call('location.current');
      } catch (error) {
        if (!IOS || performance.now() > deadline) throw error;
      }
      await new Promise((resolve) => setTimeout(resolve, 200));
    }
  };
  const locate = async () => {
    const { latitude, longitude } = await position();
    return { latitude, longitude, ...(await hyperpane.call('location.requestPermission')) };
  };
  // The consumer leaves `settings` undeclared, so its call shows the undeclared error.
  const capabilities = async () => ({
    push: await push(),
    widget: await settle(
      hyperpane.call('widget.update', { title: 'Probe', body: 'Written by the consumer probe' })),
    device: await settle(hyperpane.call('device.info')),
    clipboard: await settle(hyperpane.call('clipboard.write', { text: CLIPBOARD })
      .then(() => hyperpane.call('clipboard.read'))),
    keychain: await settle(keychain()),
    haptics: await settle(Promise.all([
      hyperpane.call('haptics.impact', { style: 'rigid' }),
      hyperpane.call('haptics.notification', { type: 'success' }),
      hyperpane.call('haptics.selection'),
    ])),
    settings: await settle(hyperpane.call('settings.open')),
    location: await settle(locate()),
    biometrics: {
      status: await settle(hyperpane.call('biometrics.status')),
      // LocalAuthentication raises an exception for an empty reason; the host refuses it first.
      authenticate: await settle(hyperpane.call('biometrics.authenticate', { reason: '' })),
    },
    // Arguments each capability refuses before it presents anything, which would wait for a tap.
    share: await settle(hyperpane.call('share.show', {})),
    photos: await settle(hyperpane.call('photos.pick', { limit: -1 })),
    files: await settle(hyperpane.call('files.pick', { types: ['hyperpane.unknown'] })),
    webAuth: await settle(
      hyperpane.call('webAuth.start', { url: 'http://example.com/', callbackScheme: 'consumer' })),
  });

  window.addEventListener('load', async () => {
    const saved = sessionStorage.getItem(SAVED);
    if (saved === null) {
      const report = await exercise();
      sessionStorage.setItem(SAVED, JSON.stringify({ report, errors }));
      location.reload();
      return;
    }
    sessionStorage.removeItem(SAVED);
    const first = JSON.parse(saved);
    await hydrated();
    const reload = { path: location.pathname, page: text('#page') };
    const report = {
      ...first.report,
      reload,
      bridge: await bridge(),
      capabilities: await capabilities(),
      errors: [...first.errors, ...errors],
    };
    window.ipc.postMessage(JSON.stringify({ type: 'report', report }));
  });
})();
