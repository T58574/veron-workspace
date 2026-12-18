import { describe, expect, it } from 'vitest';
import { buildAgyThemeFile, mixHex, toOpaqueHex } from './agyTheme';
import { THEME_PRESETS, resolvePresetTheme } from './theme';

const HEX6_RE = /^#[0-9a-f]{6}$/;

describe('agyTheme', () => {
  it('converts rgba and short hex values into opaque 6-digit hex', () => {
    expect(toOpaqueHex('#abc', '#000000', '#111111')).toBe('#aabbcc');
    expect(toOpaqueHex('rgba(255, 255, 255, 0.5)', '#000000', '#111111')).toBe('#808080');
    expect(toOpaqueHex('#ffffff80', '#000000', '#111111')).toBe('#808080');
    expect(toOpaqueHex('not-a-color', '#000000', '#123456')).toBe('#123456');
  });

  it('blends two hex colors smoothly', () => {
    expect(mixHex('#000000', '#ffffff', 0)).toBe('#000000');
    expect(mixHex('#000000', '#ffffff', 1)).toBe('#ffffff');
    expect(mixHex('#000000', '#ffffff', 0.5)).toBe('#808080');
  });

  it('produces valid agy native JSON themes for all built-in Veron presets', () => {
    for (const preset of THEME_PRESETS) {
      const resolved = resolvePresetTheme(preset);
      const agyTheme = buildAgyThemeFile(resolved);

      expect(agyTheme.name).toBe('veron');
      expect(agyTheme.base).toBe(resolved.isLight ? 'light' : 'dark');
      expect(Object.keys(agyTheme.colors).length).toBeGreaterThanOrEqual(18);
      for (const value of Object.values(agyTheme.colors)) {
        expect(value).toMatch(HEX6_RE);
      }
    }
  });
});
