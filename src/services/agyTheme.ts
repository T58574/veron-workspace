import { VeronTheme } from './theme';

/**
 * Native Antigravity CLI (`agy 1.6.0+`) custom theme file stored at
 * `~/.gemini/antigravity-cli/themes/veron.json`.
 */
export interface AgyThemeFile {
  name: string;
  base: 'dark' | 'light';
  colors: Record<string, string>;
}

export const AGY_VERON_THEME_NAME = 'veron';

function parseHexRgb(raw: string): [number, number, number] | null {
  const s = raw.trim();
  if (!s.startsWith('#')) return null;
  if (s.length === 4 && /^#[0-9a-fA-F]{3}$/.test(s)) {
    return [
      parseInt(s[1] + s[1], 16),
      parseInt(s[2] + s[2], 16),
      parseInt(s[3] + s[3], 16),
    ];
  }
  if ((s.length === 7 || s.length === 9) && /^#[0-9a-fA-F]{6,8}$/.test(s)) {
    return [
      parseInt(s.slice(1, 3), 16),
      parseInt(s.slice(3, 5), 16),
      parseInt(s.slice(5, 7), 16),
    ];
  }
  return null;
}

function rgbToHex(r: number, g: number, b: number): string {
  const clamp = (n: number) => Math.max(0, Math.min(255, Math.round(n)));
  return (
    '#' +
    [clamp(r), clamp(g), clamp(b)]
      .map((n) => n.toString(16).padStart(2, '0'))
      .join('')
  );
}

/**
 * Normalizes any CSS color token to an opaque `#rrggbb` string.
 * Supports `#rgb`, `#rrggbb`, `#rrggbbaa`, and `rgb(r, g, b)` / `rgba(r, g, b, a)`
 * (blending alpha colors over `backdropHex` so AGY always receives crisp opaque hex).
 */
export function toOpaqueHex(raw: string, backdropHex: string, fallbackHex: string): string {
  const trimmed = raw.trim();
  const hex = parseHexRgb(trimmed);
  if (hex) {
    if (trimmed.length === 9) {
      const alpha = parseInt(trimmed.slice(7, 9), 16) / 255;
      const bg = parseHexRgb(backdropHex) ?? [28, 28, 26];
      return rgbToHex(
        bg[0] * (1 - alpha) + hex[0] * alpha,
        bg[1] * (1 - alpha) + hex[1] * alpha,
        bg[2] * (1 - alpha) + hex[2] * alpha
      );
    }
    return rgbToHex(hex[0], hex[1], hex[2]);
  }

  const rgbaMatch = trimmed.match(
    /^rgba?\(\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)(?:\s*,\s*(\d+(?:\.\d+)?))?\s*\)$/i
  );
  if (rgbaMatch) {
    const r = Number(rgbaMatch[1]);
    const g = Number(rgbaMatch[2]);
    const b = Number(rgbaMatch[3]);
    const a = rgbaMatch[4] !== undefined ? Math.max(0, Math.min(1, Number(rgbaMatch[4]))) : 1;
    if (a < 1) {
      const bg = parseHexRgb(backdropHex) ?? [28, 28, 26];
      return rgbToHex(
        bg[0] * (1 - a) + r * a,
        bg[1] * (1 - a) + g * a,
        bg[2] * (1 - a) + b * a
      );
    }
    return rgbToHex(r, g, b);
  }

  return fallbackHex;
}

/** Blends `tintHex` onto `baseHex` with weight in `[0, 1]`. */
export function mixHex(baseHex: string, tintHex: string, weight: number): string {
  const base = parseHexRgb(baseHex) ?? [28, 28, 26];
  const tint = parseHexRgb(tintHex) ?? base;
  const w = Math.max(0, Math.min(1, weight));
  return rgbToHex(
    base[0] * (1 - w) + tint[0] * w,
    base[1] * (1 - w) + tint[1] * w,
    base[2] * (1 - w) + tint[2] * w
  );
}

/**
 * Builds the native `agy 1.6.0+` custom theme payload from a resolved Veron theme.
 */
export function buildAgyThemeFile(theme: VeronTheme): AgyThemeFile {
  const defaultBg = theme.isLight ? '#faf9f5' : '#1c1c1a';
  const defaultFg = theme.isLight ? '#141413' : '#ecebe6';
  const surface = toOpaqueHex(theme.bgCard, defaultBg, defaultBg);
  const accent = toOpaqueHex(theme.accent, surface, '#d97757');
  const textPrimary = toOpaqueHex(theme.textPrimary, surface, defaultFg);
  const textMuted = toOpaqueHex(theme.textMuted, surface, theme.isLight ? '#6b6a64' : '#8b887e');
  const border = toOpaqueHex(theme.borderSubtle, surface, theme.isLight ? '#d8d6ce' : '#302f2b');
  const hoverBg = toOpaqueHex(theme.bgElevated, surface, mixHex(surface, textPrimary, 0.08));
  const dimFg = toOpaqueHex(theme.xterm.brightBlack, surface, textMuted);

  const success = toOpaqueHex(theme.modeTokens.success, surface, theme.xterm.green);
  const danger = toOpaqueHex(theme.modeTokens.danger, surface, theme.xterm.red);
  const warning = toOpaqueHex(theme.modeTokens.warning, surface, theme.xterm.yellow);
  const toolFg = toOpaqueHex(theme.xterm.blue, surface, accent);
  const taskFg = toOpaqueHex(theme.xterm.magenta, surface, accent);
  const linkFg = toOpaqueHex(theme.xterm.cyan, surface, toolFg);

  const diffBgWeight = theme.isLight ? 0.14 : 0.18;
  const diffWordWeight = theme.isLight ? 0.28 : 0.34;

  return {
    name: AGY_VERON_THEME_NAME,
    base: theme.isLight ? 'light' : 'dark',
    colors: {
      accent,
      userFg: accent,
      agentFg: textPrimary,
      border,
      toolFg,
      taskFg,
      linkFg,
      errorFg: danger,
      warningFg: warning,
      mutedFg: textMuted,
      dimFg,
      hoverBg,
      addFg: success,
      addBg: mixHex(surface, success, diffBgWeight),
      addWordBg: mixHex(surface, success, diffWordWeight),
      removeFg: danger,
      removeBg: mixHex(surface, danger, diffBgWeight),
      removeWordBg: mixHex(surface, danger, diffWordWeight),
      lineNumFg: dimFg,
      searchBg: mixHex(surface, accent, theme.isLight ? 0.18 : 0.24),
      searchActiveBg: accent,
    },
  };
}
