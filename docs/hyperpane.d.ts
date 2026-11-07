// window.hyperpane, which the hyperpane host defines in every page it shows.
// In a browser it is undefined. docs/consumption.md describes the bridge.

/** The host's error shape, which a rejected call carries. */
export interface HyperpaneError {
  kind: string;
  message: string;
  remedy: string;
}

/** What `app.launch` returns: the URL that launched the app, or `null`. */
export type Launch = { url: string } | null;

/** The data of `app.opened`: a URL that opened the running app. */
export interface Opened {
  url: string;
}

export interface Hyperpane {
  /** Rejects with a {@link HyperpaneError}. */
  call(name: 'app.launch'): Promise<Launch>;
  call(name: string, args?: object): Promise<unknown>;
  /** Returns a function that removes `handler`. */
  on(name: 'app.opened', handler: (data: Opened) => void): () => void;
  on(name: string, handler: (data: unknown) => void): () => void;
}

declare global {
  var hyperpane: Hyperpane | undefined;
}
