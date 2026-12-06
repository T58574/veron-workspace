/**
 * The storage seam of the preferences.
 *
 * Everything that survives a restart goes through this interface: the browser
 * implementation in production and an in-memory one in the tests. The callers
 * never touch `localStorage` directly, so a setting can be tested without a
 * browser and the storage can be swapped in one place.
 */
export interface PreferenceStorage {
  get(key: string): string | null;
  set(key: string, value: string): void;
  remove(key: string): void;
}

/**
 * The browser storage.
 *
 * Every access is guarded: a private mode or a full quota must not break the
 * app, it only means the preference is not remembered.
 */
export const browserStorage: PreferenceStorage = {
  get: (key) => {
    try {
      return window.localStorage.getItem(key);
    } catch {
      return null;
    }
  },
  set: (key, value) => {
    try {
      window.localStorage.setItem(key, value);
    } catch {
      // Private mode or quota exceeded: the preference is not remembered.
    }
  },
  remove: (key) => {
    try {
      window.localStorage.removeItem(key);
    } catch {
      // Nothing to do: the value stays where it is.
    }
  },
};

/** An in-memory storage for the tests. */
export function createMemoryStorage(seed: Record<string, string> = {}): PreferenceStorage {
  const map = new Map<string, string>(Object.entries(seed));
  return {
    get: (key) => map.get(key) ?? null,
    set: (key, value) => {
      map.set(key, value);
    },
    remove: (key) => {
      map.delete(key);
    },
  };
}
