import { useSyncExternalStore } from 'react';
import {
  BrowserPreferences,
  getBrowserPreferences,
  subscribeBrowserPreferences,
} from '../services/preferences';

/**
 * The preferences of the browser, live.
 *
 * The preferences live in the storage of the browser. The settings panel
 * writes them there, and every component that acts on them reads them
 * through this hook, so a change takes effect at once instead of the next
 * time the browser is opened.
 */
export function useBrowserPreferences(): BrowserPreferences {
  return useSyncExternalStore(
    subscribeBrowserPreferences,
    getBrowserPreferences,
    getBrowserPreferences
  );
}
