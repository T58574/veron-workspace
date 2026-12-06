import { describe, it, expect } from 'vitest';
import {
  DEFAULT_THEME_ID,
  loadThemeSettings,
  resolveTheme,
  saveThemeSettings,
  ThemeSettings,
} from './theme';
import { BRAND_PALETTE, THEME_PRESETS } from './themePresets';
import { createMemoryStorage } from './preferenceStorage';

describe('resolveTheme', () => {
  it('exposes only the brand palette presets', () => {
    expect(THEME_PRESETS.map((p) => p.id)).toEqual(['brand-dark', 'brand-light']);
    expect(THEME_PRESETS[0].bgCanvas).toBe(BRAND_PALETTE.dark);
    expect(THEME_PRESETS[0].accent).toBe(BRAND_PALETTE.orange);
    expect(THEME_PRESETS[1].bgCanvas).toBe(BRAND_PALETTE.light);
    expect(THEME_PRESETS[1].bgCard).toBe(BRAND_PALETTE.lightGray);
  });

  it('falls back to the first preset for an unknown id', () => {
    const theme = resolveTheme({ selectedThemeId: 'does-not-exist' } as never);
    expect(theme.name).toBe(THEME_PRESETS[0].name);
  });

  it('returns the preset colours for a known id', () => {
    const preset = THEME_PRESETS[1];
    const theme = resolveTheme({ selectedThemeId: preset.id } as never);
    expect(theme.accent).toBe(preset.accent);
    expect(theme.bgCanvas).toBe(preset.bgCanvas);
    expect(theme.isLight).toBe(true);
  });

  it('keeps a stable identity for the same settings', () => {
    const settings = { selectedThemeId: THEME_PRESETS[0].id } as never;
    expect(resolveTheme(settings)).toBe(resolveTheme(settings));
  });

  it('returns a different theme for different settings', () => {
    const a = resolveTheme({ selectedThemeId: THEME_PRESETS[0].id } as never);
    const b = resolveTheme({ selectedThemeId: THEME_PRESETS[1].id } as never);
    expect(a).not.toBe(b);
  });

  it('resolves and persists saved custom themes with auto light/dark detection', () => {
    const storage = createMemoryStorage();
    const settings: ThemeSettings = {
      selectedThemeId: 'user-1',
      customAccent: null,
      customThemes: [
        {
          id: 'user-1',
          name: 'Warm Paper',
          accent: '#6799E2',
          bgCanvas: '#faf9f5',
          bgCard: '#e8e6dc',
        },
      ],
    };
    saveThemeSettings(settings, storage);
    const loaded = loadThemeSettings(storage);
    expect(loaded.selectedThemeId).toBe('user-1');
    expect(loaded.customThemes).toHaveLength(1);

    const resolved = resolveTheme(loaded);
    expect(resolved.name).toBe('Warm Paper');
    expect(resolved.accent).toBe('#6799e2');
    expect(resolved.bgCanvas).toBe('#faf9f5');
    expect(resolved.isLight).toBe(true);
    expect(resolved.xterm.background).toBe('#e8e6dc');
  });

  it('migrates legacy preset ids to brand-dark', () => {
    const storage = createMemoryStorage({
      veron_theme_settings: JSON.stringify({ selectedThemeId: 'oled-black' }),
    });
    const loaded = loadThemeSettings(storage);
    expect(loaded.selectedThemeId).toBe(DEFAULT_THEME_ID);
  });

  it('always paints the terminal canvas with the card colour', () => {
    const preset = THEME_PRESETS[0];
    const theme = resolveTheme({ selectedThemeId: preset.id } as never);
    expect(theme.xterm.background).toBe(theme.bgCard);
  });
});
