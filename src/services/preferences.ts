/**
 * The preferences of the app: everything that is stored between the runs.
 *
 * This module is the only place that knows the storage keys and the shape of
 * the stored values. A setting has one owner, one key and one default — instead
 * of a key in one component and a default in another.
 */
import { browserStorage, PreferenceStorage } from './preferenceStorage';
import { CapturePathFormat } from '../types';

export type BrowserOpenTarget = 'veron' | 'chromium';
export type BrowserAnnotationMode = 'always' | 'on_request' | 'disabled';
export type BrowserTrafficRouting = 'direct' | 'socks5' | 'ssh';
export type LocalEchoMode = 'auto' | 'always' | 'off';

/** Every key the app writes. One list, so a key cannot drift between modules. */
export const PREFERENCE_KEYS = {
  theme: 'veron_theme_settings',
  capturePathFormat: 'veron_capture_format',
  defaultCwd: 'veron_default_cwd',
  language: 'veron_language',
  settingsTab: 'veron_settings_tab',
  capturesViewMode: 'veron_captures_view_mode',
  localEcho: 'veron_local_echo',
  remoteIp: 'veron_remote_ip',
  activeWorkspace: 'veron_active_workspace',
  workspaceSlots: 'veron_workspace_slots',
  layoutRatios: 'veron_layout_ratios',
  browserWidth: 'veron_browser_width',
  browserUrl: 'veron_browser_url',
  browserServerId: 'veron_browser_server_id',
  browserOpen: 'veron_browser_open',
  soundEnabled: 'veron_sound_enabled',
  soundVolume: 'veron_sound_volume',
  browserManageEnabled: 'veron_browser_manage_enabled',
  browserDefaultOpen: 'veron_browser_default_open',
  browserLocalOpen: 'veron_browser_local_open',
  browserShowFullUrl: 'veron_browser_show_full_url',
  browserAnnotationScreenshots: 'veron_browser_annotation_screenshots',
  browserTrafficRouting: 'veron_browser_traffic_routing',
  agyThemeSyncEnabled: 'veron_agy_theme_sync',
} as const;

/** The key of the per-status sound preference. */
export function soundStatusKey(status: string): string {
  return `veron_sound_${status}`;
}

/* --- Generic accessors -------------------------------------------------- */

export function readString(key: string, fallback = '', storage: PreferenceStorage = browserStorage): string {
  const value = storage.get(key);
  return value === null ? fallback : value;
}

export function writeString(key: string, value: string, storage: PreferenceStorage = browserStorage): void {
  storage.set(key, value);
}

export function readBoolean(key: string, fallback: boolean, storage: PreferenceStorage = browserStorage): boolean {
  const value = storage.get(key);
  if (value === null) return fallback;
  return value === 'true';
}

export function writeBoolean(key: string, value: boolean, storage: PreferenceStorage = browserStorage): void {
  storage.set(key, value ? 'true' : 'false');
}

export function readJson<T>(key: string, fallback: T, storage: PreferenceStorage = browserStorage): T {
  const raw = storage.get(key);
  if (raw === null) return fallback;
  try {
    const parsed = JSON.parse(raw);
    return parsed === null || parsed === undefined ? fallback : (parsed as T);
  } catch {
    // A broken value must not take the app down: the default wins.
    return fallback;
  }
}

export function writeJson(key: string, value: unknown, storage: PreferenceStorage = browserStorage): void {
  try {
    storage.set(key, JSON.stringify(value));
  } catch {
    // The value is not serialisable: nothing to store.
  }
}

export function removePreference(key: string, storage: PreferenceStorage = browserStorage): void {
  storage.remove(key);
}

/* --- The preferences of the app ------------------------------------------ */

export interface BrowserPreferences {
  /** Whether Veron may drive the built-in browser. */
  manageEnabled: boolean;
  /** Where a link opens when the user does not say otherwise. */
  defaultOpen: BrowserOpenTarget;
  /** Where a local development server opens. */
  localOpen: BrowserOpenTarget;
  /** Whether the address bar shows the path, the query and the hash. */
  showFullUrl: boolean;
  /** When the page is captured for the agent. */
  annotationScreenshots: BrowserAnnotationMode;
  /** Which route the traffic of the browser takes. */
  trafficRouting: BrowserTrafficRouting;
}

export const DEFAULT_BROWSER_PREFERENCES: BrowserPreferences = {
  manageEnabled: true,
  defaultOpen: 'veron',
  localOpen: 'veron',
  showFullUrl: false,
  annotationScreenshots: 'on_request',
  trafficRouting: 'direct',
};

function readEnum<T extends string>(
  key: string,
  allowed: readonly T[],
  fallback: T,
  storage: PreferenceStorage = browserStorage
): T {
  const value = storage.get(key);
  return value !== null && (allowed as readonly string[]).includes(value) ? (value as T) : fallback;
}

export function loadBrowserPreferences(storage: PreferenceStorage = browserStorage): BrowserPreferences {
  return {
    manageEnabled: readBoolean(PREFERENCE_KEYS.browserManageEnabled, true, storage),
    defaultOpen: readEnum(PREFERENCE_KEYS.browserDefaultOpen, ['veron', 'chromium'], 'veron', storage),
    localOpen: readEnum(PREFERENCE_KEYS.browserLocalOpen, ['veron', 'chromium'], 'veron', storage),
    showFullUrl: readBoolean(PREFERENCE_KEYS.browserShowFullUrl, false, storage),
    annotationScreenshots: readEnum(
      PREFERENCE_KEYS.browserAnnotationScreenshots,
      ['always', 'on_request', 'disabled'],
      'on_request',
      storage
    ),
    trafficRouting: readEnum(
      PREFERENCE_KEYS.browserTrafficRouting,
      ['direct', 'socks5', 'ssh'],
      'direct',
      storage
    ),
  };
}

/**
 * The listeners of the browser preferences.
 *
 * The preferences live in the storage of the browser, so a component that
 * reads them has to learn about a change somehow. Without this the settings
 * would only take effect the next time the browser is opened.
 */
const browserPreferenceListeners = new Set<() => void>();

/** Calls back when the preferences of the browser change. */
export function subscribeBrowserPreferences(listener: () => void): () => void {
  browserPreferenceListeners.add(listener);
  return () => {
    browserPreferenceListeners.delete(listener);
  };
}

/**
 * The cached preferences.
 *
 * The snapshot of a store has to keep its identity between two reads, or
 * every reader would see a change on every render.
 */
let browserPreferencesSnapshot: BrowserPreferences | null = null;

/** The preferences of the browser, as a stable value. */
export function getBrowserPreferences(): BrowserPreferences {
  if (!browserPreferencesSnapshot) {
    browserPreferencesSnapshot = loadBrowserPreferences();
  }
  return browserPreferencesSnapshot;
}

export function saveBrowserPreferences(
  preferences: BrowserPreferences,
  storage: PreferenceStorage = browserStorage
): void {
  writeBoolean(PREFERENCE_KEYS.browserManageEnabled, preferences.manageEnabled, storage);
  writeString(PREFERENCE_KEYS.browserDefaultOpen, preferences.defaultOpen, storage);
  writeString(PREFERENCE_KEYS.browserLocalOpen, preferences.localOpen, storage);
  writeBoolean(PREFERENCE_KEYS.browserShowFullUrl, preferences.showFullUrl, storage);
  writeString(PREFERENCE_KEYS.browserAnnotationScreenshots, preferences.annotationScreenshots, storage);
  writeString(PREFERENCE_KEYS.browserTrafficRouting, preferences.trafficRouting, storage);

  browserPreferencesSnapshot = null;
  for (const listener of browserPreferenceListeners) {
    listener();
  }
}

export function loadCapturePathFormat(storage: PreferenceStorage = browserStorage): CapturePathFormat {
  return readEnum(
    PREFERENCE_KEYS.capturePathFormat,
    ['absolute', 'relative', 'markdown'] as const,
    'absolute',
    storage
  ) as CapturePathFormat;
}

export function saveCapturePathFormat(
  format: CapturePathFormat,
  storage: PreferenceStorage = browserStorage
): void {
  writeString(PREFERENCE_KEYS.capturePathFormat, format, storage);
}

export function loadDefaultCwd(storage: PreferenceStorage = browserStorage): string | null {
  return storage.get(PREFERENCE_KEYS.defaultCwd) || null;
}

export function saveDefaultCwd(cwd: string | null, storage: PreferenceStorage = browserStorage): void {
  if (cwd) {
    storage.set(PREFERENCE_KEYS.defaultCwd, cwd);
  } else {
    storage.remove(PREFERENCE_KEYS.defaultCwd);
  }
}

export function loadAgyThemeSyncEnabled(storage: PreferenceStorage = browserStorage): boolean {
  return readBoolean(PREFERENCE_KEYS.agyThemeSyncEnabled, false, storage);
}

export function saveAgyThemeSyncEnabled(
  enabled: boolean,
  storage: PreferenceStorage = browserStorage
): void {
  writeBoolean(PREFERENCE_KEYS.agyThemeSyncEnabled, enabled, storage);
}

export function loadLocalEchoMode(storage: PreferenceStorage = browserStorage): LocalEchoMode {
  const raw = storage.get(PREFERENCE_KEYS.localEcho);
  if (raw === 'always' || raw === 'true') return 'always';
  if (raw === 'off' || raw === 'false') return 'off';
  return 'auto';
}

export function saveLocalEchoMode(
  mode: LocalEchoMode,
  storage: PreferenceStorage = browserStorage
): void {
  writeString(PREFERENCE_KEYS.localEcho, mode, storage);
}
