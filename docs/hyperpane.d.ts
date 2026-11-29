// window.hyperpane, which the hyperpane host defines in every page it shows.
// In a browser it is undefined. docs/consumption.md describes the bridge.

/** The host's error shape, which a rejected call carries. */
export interface HyperpaneError {
  kind: string;
  message: string;
  remedy: string;
}

/** How the person responded to a notification; the data of `push.opened`. */
export interface NotificationResponse {
  /** `com.apple.UNNotificationDefaultActionIdentifier` for a tap, or the `id` of the chosen action. */
  action: string;
  userInfo: Record<string, unknown>;
  /** What the person typed, for an action with `input`. */
  text?: string;
}

/** What `app.launch` returns: the URL or the notification that launched the app, or `null`. */
export type Launch = { url: string } | { notification: NotificationResponse } | null;

/** The data of `app.opened`: a URL that opened the running app. */
export interface Opened {
  url: string;
}

/**
 * The data of `push.received`, a notification that arrived in the foreground,
 * and of `push.background`, a notification with `content-available`.
 */
export interface Received {
  userInfo: Record<string, unknown>;
}

/** The arguments of `push.schedule`, a local notification `seconds` from now. */
export interface Schedule {
  title: string;
  body: string;
  seconds: number;
  data?: Record<string, unknown>;
}

/** What `device.info` returns. */
export interface DeviceInfo {
  model: string;
  systemName: string;
  systemVersion: string;
  idiom: 'phone' | 'pad' | 'other';
  simulator: boolean;
  appName: string | null;
  appVersion: string | null;
  build: string | null;
  bundleId: string | null;
  locale: string;
  languages: string[];
  timeZone: string;
}

/** What `location.current` returns; distances in meters, `timestamp` in milliseconds. */
export interface Position {
  latitude: number;
  longitude: number;
  accuracy: number;
  altitude: number | null;
  altitudeAccuracy: number | null;
  timestamp: number;
}

/** What `biometrics.status` returns. */
export interface BiometricStatus {
  available: boolean;
  biometry: 'faceID' | 'touchID' | 'opticID' | 'none';
  /** Why `available` is false, as `LAError.h` names it. */
  error: string | null;
}

/** What `biometrics.authenticate` returns. */
export interface Authentication {
  authenticated: boolean;
  error: string | null;
  message: string | null;
}

/** A file the person picked; `data` is its bytes in base64. */
export interface PickedFile {
  name: string | null;
  type: string | null;
  data: string;
}

/** What the widget shows: the arguments of `widget.update`. */
export interface WidgetDocument {
  title: string;
  body: string;
}

export interface Hyperpane {
  /** Rejects with a {@link HyperpaneError}. */
  call(name: 'app.launch'): Promise<Launch>;
  call(
    name: 'push.requestPermission',
    args?: { alert?: boolean; badge?: boolean; sound?: boolean },
  ): Promise<{ granted: boolean }>;
  call(name: 'push.register'): Promise<{ token: string }>;
  call(name: 'push.setBadge', args: { count: number }): Promise<null>;
  call(name: 'push.schedule', args: Schedule): Promise<null>;
  call(name: 'widget.update', args: WidgetDocument): Promise<null>;
  call(name: 'widget.clear'): Promise<null>;
  call(name: 'clipboard.read'): Promise<{ text: string | null }>;
  call(name: 'clipboard.write', args: { text: string }): Promise<null>;
  call(
    name: 'haptics.impact',
    args?: { style?: 'light' | 'medium' | 'heavy' | 'soft' | 'rigid' },
  ): Promise<null>;
  call(name: 'haptics.notification', args: { type: 'success' | 'warning' | 'error' }): Promise<null>;
  call(name: 'haptics.selection'): Promise<null>;
  call(name: 'keychain.get', args: { key: string }): Promise<{ value: string | null }>;
  call(name: 'keychain.set', args: { key: string; value: string }): Promise<null>;
  call(name: 'keychain.delete', args: { key: string }): Promise<null>;
  call(name: 'device.info'): Promise<DeviceInfo>;
  call(name: 'settings.open'): Promise<{ opened: boolean }>;
  call(name: 'location.requestPermission'): Promise<{ granted: boolean }>;
  call(name: 'location.current'): Promise<Position>;
  call(name: 'biometrics.status'): Promise<BiometricStatus>;
  call(name: 'biometrics.authenticate', args: { reason: string }): Promise<Authentication>;
  call(
    name: 'share.show',
    args: { text?: string; url?: string },
  ): Promise<{ completed: boolean; activity: string | null }>;
  call(name: 'photos.pick', args?: { limit?: number }): Promise<{ files: PickedFile[] }>;
  call(
    name: 'files.pick',
    args?: { types?: string[]; multiple?: boolean },
  ): Promise<{ files: PickedFile[] }>;
  call(
    name: 'webAuth.start',
    args: { url: string; callbackScheme: string },
  ): Promise<{ url: string }>;
  call(name: 'signingKey.publicKey'): Promise<{ publicKey: string }>;
  call(name: 'signingKey.sign', args: { data: string; reason: string }): Promise<{ signature: string }>;
  call(name: 'signingKey.delete'): Promise<null>;
  call(name: 'trust.pin', args: { origin: string; fingerprint: string }): Promise<null>;
  /** `proxy.*` calls are the app's host library's own. */
  call(name: string, args?: object): Promise<unknown>;
  /** Returns a function that removes `handler`. */
  on(name: 'app.opened', handler: (data: Opened) => void): () => void;
  on(name: 'push.received', handler: (data: Received) => void): () => void;
  on(name: 'push.opened', handler: (data: NotificationResponse) => void): () => void;
  on(name: 'push.background', handler: (data: Received) => void): () => void;
  on(name: string, handler: (data: unknown) => void): () => void;
}

declare global {
  var hyperpane: Hyperpane | undefined;
}
