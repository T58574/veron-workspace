import { describe, it, expect } from 'vitest';
import { createMemoryStorage } from './preferenceStorage';
import {
  DEFAULT_BROWSER_PREFERENCES,
  PREFERENCE_KEYS,
  loadBrowserPreferences,
  loadCapturePathFormat,
  loadDefaultCwd,
  readJson,
  saveBrowserPreferences,
  saveCapturePathFormat,
  saveDefaultCwd,
  writeJson,
} from './preferences';
import { loadThemeSettings, mergeServerTheme, saveThemeSettings, ThemeSettings } from './theme';

describe('browser preferences', () => {
  it('falls back to the defaults when nothing is stored', () => {
    expect(loadBrowserPreferences(createMemoryStorage())).toEqual(DEFAULT_BROWSER_PREFERENCES);
  });

  it('keeps the values through a round trip', () => {
    const storage = createMemoryStorage();
    const preferences = {
      ...DEFAULT_BROWSER_PREFERENCES,
      showFullUrl: true,
      trafficRouting: 'socks5' as const,
      annotationScreenshots: 'on_request' as const,
    };
    saveBrowserPreferences(preferences, storage);
    expect(loadBrowserPreferences(storage)).toEqual(preferences);
  });

  it('ignores a value that is not one of the allowed ones', () => {
    const storage = createMemoryStorage({
      [PREFERENCE_KEYS.browserTrafficRouting]: 'telepathy',
      [PREFERENCE_KEYS.browserDefaultOpen]: 'lynx',
    });
    const preferences = loadBrowserPreferences(storage);
    expect(preferences.trafficRouting).toBe('direct');
    expect(preferences.defaultOpen).toBe('veron');
  });
});

describe('the preferences of the app', () => {
  it('reads the format of the capture paths', () => {
    const storage = createMemoryStorage();
    expect(loadCapturePathFormat(storage)).toBe('absolute');

    saveCapturePathFormat('markdown', storage);

    expect(loadCapturePathFormat(storage)).toBe('markdown');
  });

  it('remembers the default directory', () => {
    const storage = createMemoryStorage();
    expect(loadDefaultCwd(storage)).toBeNull();
    saveDefaultCwd('C:/work', storage);
    expect(loadDefaultCwd(storage)).toBe('C:/work');
    saveDefaultCwd(null, storage);
    expect(loadDefaultCwd(storage)).toBeNull();
  });

  it('survives a broken json value', () => {
    const storage = createMemoryStorage({ broken: '{not json' });
    expect(readJson('broken', { ok: true })).toEqual({ ok: true });
    writeJson('value', { a: 1 }, storage);
    expect(readJson('value', null, storage)).toEqual({ a: 1 });
  });
});

describe('mergeServerTheme', () => {
  const local: ThemeSettings = {
    selectedThemeId: 'brand-dark',
    customAccent: '#ff0000',
    customBg: '#010203',
    customCard: '#040506',
    fontFamily: 'Inter',
    fontSize: 17,
    lineHeight: 1.4,
  };

  it('takes the two fields the server owns', () => {
    const merged = mergeServerTheme(local, { theme_id: 'brand-light', custom_accent: '#00ff00' });
    expect(merged.selectedThemeId).toBe('brand-light');
    expect(merged.customAccent).toBe('#00ff00');
  });

  it('keeps the fields the server does not know about', () => {
    // The server stores the theme id and the accent only. Replacing the whole
    // settings object with them wiped the typography and the custom surfaces,
    // and the loss was written back to the storage.
    const merged = mergeServerTheme(local, { theme_id: 'brand-light', custom_accent: '#00ff00' });
    expect(merged.fontSize).toBe(17);
    expect(merged.lineHeight).toBe(1.4);
    expect(merged.fontFamily).toBe('Inter');
    expect(merged.customBg).toBe('#010203');
    expect(merged.customCard).toBe('#040506');
  });

  it('leaves the settings alone when the server has no theme', () => {
    expect(mergeServerTheme(local, {})).toBe(local);
  });

  it('does not lose the typography after a restart', () => {
    const storage = createMemoryStorage();
    saveThemeSettings(local, storage);

    // The start of the app: the server reports its theme, the browser reports
    // the settings it stored.
    const merged = mergeServerTheme(loadThemeSettings(storage), {
      theme_id: 'brand-dark',
      custom_accent: '#ff0000',
    });
    saveThemeSettings(merged, storage);

    const reloaded = loadThemeSettings(storage);
    expect(reloaded.fontSize).toBe(17);
    expect(reloaded.lineHeight).toBe(1.4);
    expect(reloaded.customBg).toBe('#010203');
    expect(reloaded.customCard).toBe('#040506');
  });
});
