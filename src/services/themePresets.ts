import { VeronPreset, VeronModeTokens } from './theme';

/**
 * Single source of truth for the Veron personal brand palette.
 */
export const BRAND_PALETTE = {
  dark: '#141413',
  light: '#faf9f5',
  midGray: '#b0aea5',
  lightGray: '#e8e6dc',
  orange: '#d97757',
  blue: '#6799E2',
  green: '#87A26A',
} as const;

export const DEFAULT_THEME_ID = 'brand-dark';

// Quick swatches for the custom theme builder — anchored in the brand palette
export const QUICK_ACCENT_SWATCHES = [
  { name: 'Brand Orange', hex: BRAND_PALETTE.orange },
  { name: 'Brand Blue', hex: BRAND_PALETTE.blue },
  { name: 'Brand Green', hex: BRAND_PALETTE.green },
  { name: 'Mid Gray', hex: BRAND_PALETTE.midGray },
];

export const QUICK_BG_SWATCHES = [
  { name: 'Brand Dark', hex: BRAND_PALETTE.dark },
  { name: 'Brand Light', hex: BRAND_PALETTE.light },
  { name: 'Deep Ink', hex: '#0d0d0c' },
  { name: 'Warm Stone', hex: '#1c1b19' },
];

export const QUICK_SURFACE_SWATCHES = [
  { name: 'Dark Card', hex: '#1c1c1a' },
  { name: 'Brand Sand', hex: BRAND_PALETTE.lightGray },
  { name: 'Warm Slate', hex: '#242320' },
  { name: 'Paper', hex: '#f2f0e8' },
];

/**
 * Color math utilities
 */
export function hexToRgb(hex: string): { r: number; g: number; b: number } | null {
  const clean = hex.replace('#', '').trim();
  if (clean.length === 3) {
    const r = parseInt(clean[0] + clean[0], 16);
    const g = parseInt(clean[1] + clean[1], 16);
    const b = parseInt(clean[2] + clean[2], 16);
    if (isNaN(r) || isNaN(g) || isNaN(b)) return null;
    return { r, g, b };
  }
  if (clean.length === 6) {
    const r = parseInt(clean.substring(0, 2), 16);
    const g = parseInt(clean.substring(2, 4), 16);
    const b = parseInt(clean.substring(4, 6), 16);
    if (isNaN(r) || isNaN(g) || isNaN(b)) return null;
    return { r, g, b };
  }
  return null;
}

export function rgbToHex(r: number, g: number, b: number): string {
  const clamp = (val: number) => Math.max(0, Math.min(255, Math.round(val)));
  return '#' + [clamp(r), clamp(g), clamp(b)].map((x) => x.toString(16).padStart(2, '0')).join('');
}

/**
 * Re-alpha an opaque colour (hex or rgb()) into a translucent rgba() string.
 */
export function withAlpha(color: string, alpha: number): string {
  const rgb = hexToRgb(color);
  if (rgb) return `rgba(${rgb.r}, ${rgb.g}, ${rgb.b}, ${alpha})`;
  const match = color.match(/rgba?\(\s*(\d+)[,\s]+(\d+)[,\s]+(\d+)/);
  if (match) return `rgba(${match[1]}, ${match[2]}, ${match[3]}, ${alpha})`;
  return color;
}

export function getLuminance(r: number, g: number, b: number): number {
  const a = [r, g, b].map((v) => {
    const s = v / 255;
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  });
  return 0.2126 * a[0] + 0.7152 * a[1] + 0.0722 * a[2];
}

export function isLightHex(hex: string): boolean {
  const rgb = hexToRgb(hex);
  if (!rgb) return false;
  return getLuminance(rgb.r, rgb.g, rgb.b) > 0.45;
}

export function getContrastForeground(hex: string): string {
  const rgb = hexToRgb(hex);
  if (!rgb) return BRAND_PALETTE.light;
  const lum = getLuminance(rgb.r, rgb.g, rgb.b);
  // WCAG AA contrast check against Brand Dark (#141413) vs Brand Light (#faf9f5)
  const contrastDark = (lum + 0.05) / (0.0078 + 0.05);
  const contrastLight = (0.953 + 0.05) / (lum + 0.05);
  return contrastDark >= contrastLight ? BRAND_PALETTE.dark : BRAND_PALETTE.light;
}

export function adjustBrightness(hex: string, percent: number): string {
  const rgb = hexToRgb(hex);
  if (!rgb) return hex;
  if (percent >= 0) {
    const t = Math.min(1, percent / 100);
    return rgbToHex(
      rgb.r + (255 - rgb.r) * t,
      rgb.g + (255 - rgb.g) * t,
      rgb.b + (255 - rgb.b) * t
    );
  }
  const factor = Math.max(0, 1 + percent / 100);
  return rgbToHex(rgb.r * factor, rgb.g * factor, rgb.b * factor);
}

/**
 * Interface chrome tokens for dark themes.
 */
export const DARK_MODE_TOKENS: VeronModeTokens = {
  overlay: 'rgba(10, 10, 9, 0.68)',
  control: 'rgba(250, 249, 245, 0.06)',
  controlHover: 'rgba(250, 249, 245, 0.12)',
  hover: 'rgba(250, 249, 245, 0.04)',
  borderStrong: 'rgba(250, 249, 245, 0.16)',
  danger: '#e06c58',
  dangerSoft: 'rgba(224, 108, 88, 0.14)',
  success: BRAND_PALETTE.green,
  warning: BRAND_PALETTE.orange,
  shadow: 'rgba(0, 0, 0, 0.65)',
};

/**
 * Interface chrome tokens for light themes.
 */
export const LIGHT_MODE_TOKENS: VeronModeTokens = {
  overlay: 'rgba(20, 20, 19, 0.42)',
  control: 'rgba(20, 20, 19, 0.05)',
  controlHover: 'rgba(20, 20, 19, 0.10)',
  hover: 'rgba(20, 20, 19, 0.04)',
  borderStrong: 'rgba(20, 20, 19, 0.18)',
  danger: '#c94a38',
  dangerSoft: 'rgba(201, 74, 56, 0.12)',
  success: '#5a7840',
  warning: '#b85c3c',
  shadow: 'rgba(20, 20, 19, 0.12)',
};

/**
 * Built-in Theme Presets — strictly our brand palette.
 */
export const THEME_PRESETS: VeronPreset[] = [
  {
    id: 'brand-dark',
    name: 'Brand Dark',
    description: 'Deep warm dark canvas (#141413) with signature orange accent',
    isLight: false,
    accent: BRAND_PALETTE.orange,
    accentHover: '#e38a6b',
    accentMuted: withAlpha(BRAND_PALETTE.orange, 0.16),
    accentGlow: withAlpha(BRAND_PALETTE.orange, 0.34),
    accentFg: BRAND_PALETTE.dark,
    bgCanvas: BRAND_PALETTE.dark,
    bgSidebar: '#0f0f0e',
    bgCard: '#1c1c1a',
    bgCardHeader: '#232320',
    bgElevated: '#2a2926',
    borderSubtle: 'rgba(250, 249, 245, 0.08)',
    borderAccent: withAlpha(BRAND_PALETTE.orange, 0.42),
    textPrimary: BRAND_PALETTE.light,
    textMuted: BRAND_PALETTE.midGray,
    modeTokens: DARK_MODE_TOKENS,
    xterm: {
      foreground: BRAND_PALETTE.light,
      cursor: BRAND_PALETTE.orange,
      cursorAccent: BRAND_PALETTE.dark,
      selectionBackground: withAlpha(BRAND_PALETTE.orange, 0.28),
      black: '#1c1c1a',
      red: '#e06c58',
      green: BRAND_PALETTE.green,
      yellow: BRAND_PALETTE.orange,
      blue: BRAND_PALETTE.blue,
      magenta: '#c98bd9',
      cyan: '#6bb8c9',
      white: BRAND_PALETTE.lightGray,
      brightBlack: '#6e6c65',
      brightRed: '#f0826f',
      brightGreen: '#9ebb7f',
      brightYellow: '#e89375',
      brightBlue: '#84b0eb',
      brightMagenta: '#dca6ea',
      brightCyan: '#88cddb',
      brightWhite: BRAND_PALETTE.light,
    },
  },
  {
    id: 'brand-light',
    name: 'Brand Light',
    description: 'Warm paper canvas (#faf9f5) with soft stone surfaces (#e8e6dc)',
    isLight: true,
    accent: BRAND_PALETTE.orange,
    accentHover: '#c76444',
    accentMuted: withAlpha(BRAND_PALETTE.orange, 0.14),
    accentGlow: withAlpha(BRAND_PALETTE.orange, 0.26),
    accentFg: BRAND_PALETTE.dark,
    bgCanvas: BRAND_PALETTE.light,
    bgSidebar: '#f1efe7',
    bgCard: BRAND_PALETTE.lightGray,
    bgCardHeader: '#dfddd2',
    bgElevated: '#ffffff',
    borderSubtle: 'rgba(20, 20, 19, 0.09)',
    borderAccent: withAlpha(BRAND_PALETTE.orange, 0.45),
    textPrimary: BRAND_PALETTE.dark,
    textMuted: '#5f5d56',
    modeTokens: LIGHT_MODE_TOKENS,
    xterm: {
      foreground: BRAND_PALETTE.dark,
      cursor: BRAND_PALETTE.orange,
      cursorAccent: BRAND_PALETTE.light,
      selectionBackground: withAlpha(BRAND_PALETTE.orange, 0.24),
      selectionForeground: BRAND_PALETTE.dark,
      black: BRAND_PALETTE.dark,
      red: '#c44b38',
      green: '#5a7840',
      yellow: '#b35a38',
      blue: '#3b6eb5',
      magenta: '#8c4fa0',
      cyan: '#2d7a88',
      white: '#737068',
      brightBlack: '#5f5d56',
      brightRed: '#d95b48',
      brightGreen: '#6d8f50',
      brightYellow: BRAND_PALETTE.orange,
      brightBlue: BRAND_PALETTE.blue,
      brightMagenta: '#a365b8',
      brightCyan: '#3d90a0',
      brightWhite: '#141413',
    },
  },
];

export interface CustomThemeOptions {
  id?: string;
  name?: string;
  description?: string;
  textPrimary?: string | null;
}

/**
 * Generate a complete VeronPreset from user-chosen colors, automatically
 * adapting surface elevation, borders, text contrast, and mode tokens for both
 * dark and light backgrounds.
 */
export function generateCustomTheme(
  accentHex: string,
  customBg?: string | null,
  customCard?: string | null,
  options?: CustomThemeOptions
): VeronPreset {
  const rgb = hexToRgb(accentHex) || hexToRgb(BRAND_PALETTE.orange)!;
  const hex = rgbToHex(rgb.r, rgb.g, rgb.b);

  const canvasBg = customBg && hexToRgb(customBg) ? customBg : BRAND_PALETTE.dark;
  const light = isLightHex(canvasBg);

  const hoverHex = light ? adjustBrightness(hex, -10) : adjustBrightness(hex, 12);
  const muted = `rgba(${rgb.r}, ${rgb.g}, ${rgb.b}, 0.15)`;
  const glow = `rgba(${rgb.r}, ${rgb.g}, ${rgb.b}, 0.32)`;
  const border = `rgba(${rgb.r}, ${rgb.g}, ${rgb.b}, 0.42)`;
  const fg = getContrastForeground(hex);

  const cardBg =
    customCard && hexToRgb(customCard)
      ? customCard
      : light
        ? adjustBrightness(canvasBg, -6)
        : adjustBrightness(canvasBg, 5);
  const sidebarBg = light
    ? adjustBrightness(canvasBg, -4)
    : adjustBrightness(canvasBg, -22);
  const cardHeaderBg = light
    ? adjustBrightness(cardBg, -4)
    : adjustBrightness(cardBg, 4);
  const elevatedBg = light
    ? '#ffffff'
    : adjustBrightness(cardBg, 8);

  const defaultText = light ? BRAND_PALETTE.dark : BRAND_PALETTE.light;
  const textPrimary =
    options?.textPrimary && hexToRgb(options.textPrimary)
      ? options.textPrimary
      : defaultText;
  const textMuted = light ? '#5f5d56' : BRAND_PALETTE.midGray;
  const borderSubtle = light
    ? 'rgba(20, 20, 19, 0.09)'
    : 'rgba(250, 249, 245, 0.08)';
  const modeTokens = light ? LIGHT_MODE_TOKENS : DARK_MODE_TOKENS;

  return {
    id: options?.id || 'custom',
    name: options?.name?.trim() || 'Custom Theme',
    description:
      options?.description ||
      `${canvasBg.toUpperCase()} / ${hex.toUpperCase()}`,
    isLight: light,
    accent: hex,
    accentHover: hoverHex,
    accentMuted: muted,
    accentGlow: glow,
    accentFg: fg,
    bgCanvas: canvasBg,
    bgSidebar: sidebarBg,
    bgCard: cardBg,
    bgCardHeader: cardHeaderBg,
    bgElevated: elevatedBg,
    borderSubtle,
    borderAccent: border,
    textPrimary,
    textMuted,
    modeTokens,
    xterm: light
      ? {
          ...THEME_PRESETS[1].xterm,
          foreground: textPrimary,
          cursor: hex,
          selectionBackground: `rgba(${rgb.r}, ${rgb.g}, ${rgb.b}, 0.24)`,
        }
      : {
          ...THEME_PRESETS[0].xterm,
          foreground: textPrimary,
          cursor: hex,
          selectionBackground: `rgba(${rgb.r}, ${rgb.g}, ${rgb.b}, 0.28)`,
        },
  };
}
