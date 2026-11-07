(() => {
  const calls = new Map();
  const handlers = new Map();
  let lastId = 0;
  let listening = false;
  const post = (message) => window.ipc.postMessage(JSON.stringify(message));

  const call = (name, args = {}) =>
    new Promise((resolve, reject) => {
      lastId += 1;
      calls.set(lastId, { resolve, reject });
      post({ type: 'call', id: lastId, name, args });
    });

  const on = (name, handler) => {
    if (!handlers.has(name)) handlers.set(name, new Set());
    handlers.get(name).add(handler);
    if (!listening) {
      listening = true;
      post({ type: 'listen', events: [name] });
    }
    return () => handlers.get(name).delete(handler);
  };

  const receive = (message) => {
    if (message.type === 'event') {
      for (const handler of handlers.get(message.name) ?? []) handler(message.data);
      return;
    }
    const pending = calls.get(message.id);
    if (pending === undefined) return;
    calls.delete(message.id);
    if ('error' in message) pending.reject(message.error);
    else pending.resolve(message.ok);
  };

  Object.defineProperty(window, 'hyperpane', { value: Object.freeze({ call, on, receive }) });
})();
