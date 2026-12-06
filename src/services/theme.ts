export interface XtermTheme {
  background: string;
  foreground: string;
  cursor: string;
  cursorAccent?: string;
  selectionBackground: string;
  selectionForeground?: string;
  black: string;
  red: string;
  green: string;
  yellow: string;
  blue: string;
  magenta: string;
  cyan: string;
  white: string;
  brightBlack: string;
  brightRed: string;
  brightGreen: string;
  brightYellow: string;
  brightBlue: string;
  brightMagenta: string;
  brightCyan: string;
  brightWhite: string;
}

/**
 * Xterm palette as stored in a preset.
 *
 * `background` is deliberately absent: the terminal canvas must always match
 * the card surface it is drawn on, so it is derived from `bgCard` when the
 * theme is resolved (see `resolveTheme`).
 */
export type XtermPalette = Omit<XtermTheme, 'background'>;

/**
 * Mode-wide surface tokens.
 */
export interface VeronModeTokens {
  overlay: string;
  control: string;
  controlHover: string;
  hover: string;
  borderStrong: string;
  danger: string;
  dangerSoft: string;
  success: string;
  warning: string;
  shadow: string;
}

/**
 * A complete Veron palette.
 */
export interface VeronTheme {
  id: string;
  name: string;
  description: string;
  isLight: boolean;
  accent: string;
  accentHover: string;
  accentMuted: string;
  accentGlow: string;
  accentFg: string;
  bgCanvas: string;
  bgSidebar: string;
  bgCard: string;
  bgCardHeader: string;
  bgElevated: string;
  borderSubtle: string;
  borderAccent: string;
  textPrimary: string;
  textMuted: string;
  modeTokens: VeronModeTokens;
  xterm: XtermTheme;
}

/** A theme as stored in a preset — the terminal background is not set yet. */
export type VeronPreset = Omit<VeronTheme, 'xterm'> & { xterm: XtermPalette };

/** A user-created theme saved in local preferences. */
export interface SavedCustomTheme {
  id: string;
  name: string;
  accent: string;
  bgCanvas: string;
  bgCard: string;
  textPrimary?: string | null;
}

export interface ThemeSettings {
  selectedThemeId: string;
  customAccent: string | null;
  customBg?: string | null;
  customCard?: string | null;
  customThemes?: SavedCustomTheme[];
  fontFamily?: string;
  fontSize?: number;
  lineHeight?: number;
}

export const DEFAULT_FONT_FAMILY = '"IBM Plex Mono", "Cascadia Code", "JetBrains Mono", Consolas, monospace';
export const DEFAULT_FONT_SIZE = 13;
export const DEFAULT_LINE_HEIGHT = 1.25;

import { browserStorage, PreferenceStorage } from './preferenceStorage';
import { PREFERENCE_KEYS } from './preferences';

import {
  BRAND_PALETTE,
  DEFAULT_THEME_ID,
  QUICK_ACCENT_SWATCHES,
  QUICK_BG_SWATCHES,
  QUICK_SURFACE_SWATCHES,
  THEME_PRESETS,
  DARK_MODE_TOKENS,
  LIGHT_MODE_TOKENS,
  generateCustomTheme,
  withAlpha,
} from './themePresets';

export {
  BRAND_PALETTE,
  DEFAULT_THEME_ID,
  QUICK_ACCENT_SWATCHES,
  QUICK_BG_SWATCHES,
  QUICK_SURFACE_SWATCHES,
  THEME_PRESETS,
  DARK_MODE_TOKENS,
  LIGHT_MODE_TOKENS,
  generateCustomTheme,
};

function sanitizeCustomThemes(raw: unknown): SavedCustomTheme[] {
  if (!Array.isArray(raw)) return [];
  const valid: SavedCustomTheme[] = [];
  for (const item of raw) {
    if (
      item &&
      typeof item === 'object' &&
      typeof (item as SavedCustomTheme).id === 'string' &&
      typeof (item as SavedCustomTheme).name === 'string' &&
      typeof (item as SavedCustomTheme).accent === 'string' &&
      typeof (item as SavedCustomTheme).bgCanvas === 'string' &&
      typeof (item as SavedCustomTheme).bgCard === 'string'
    ) {
      const entry = item as SavedCustomTheme;
      valid.push({
        id: entry.id,
        name: entry.name.trim() || 'Custom Theme',
        accent: entry.accent,
        bgCanvas: entry.bgCanvas,
        bgCard: entry.bgCard,
        textPrimary: typeof entry.textPrimary === 'string' ? entry.textPrimary : null,
      });
    }
  }
  return valid;
}

/**
 * Load theme settings from the preference storage.
 */
export function loadThemeSettings(storage: PreferenceStorage = browserStorage): ThemeSettings {
  try {
    const raw = storage.get(PREFERENCE_KEYS.theme);
    if (raw) {
      const parsed = JSON.parse(raw);
      if (parsed && typeof parsed.selectedThemeId === 'string') {
        const customThemes = sanitizeCustomThemes(parsed.customThemes);
        const knownPreset = THEME_PRESETS.some((t) => t.id === parsed.selectedThemeId);
        const knownCustom = customThemes.some((t) => t.id === parsed.selectedThemeId);
        const selectedThemeId =
          knownPreset || knownCustom || parsed.selectedThemeId === 'custom'
            ? parsed.selectedThemeId
            : DEFAULT_THEME_ID;

        return {
          selectedThemeId,
          customAccent: parsed.customAccent || null,
          customBg: parsed.customBg || null,
          customCard: parsed.customCard || null,
          customThemes,
          fontFamily:
            typeof parsed.fontFamily === 'string' && parsed.fontFamily.trim()
              ? parsed.fontFamily
              : DEFAULT_FONT_FAMILY,
          fontSize:
            typeof parsed.fontSize === 'number' && parsed.fontSize >= 10 && parsed.fontSize <= 28
              ? parsed.fontSize
              : DEFAULT_FONT_SIZE,
          lineHeight:
            typeof parsed.lineHeight === 'number' && parsed.lineHeight >= 0.9 && parsed.lineHeight <= 2.2
              ? parsed.lineHeight
              : DEFAULT_LINE_HEIGHT,
        };
      }
    }
  } catch (e) {
    console.warn('Failed to parse stored theme settings:', e);
  }

  return {
    selectedThemeId: DEFAULT_THEME_ID,
    customAccent: null,
    customBg: null,
    customCard: null,
    customThemes: [],
    fontFamily: DEFAULT_FONT_FAMILY,
    fontSize: DEFAULT_FONT_SIZE,
    lineHeight: DEFAULT_LINE_HEIGHT,
  };
}

/**
 * Save theme settings to the preference storage.
 */
export function saveThemeSettings(
  settings: ThemeSettings,
  storage: PreferenceStorage = browserStorage
): void {
  try {
    storage.set(PREFERENCE_KEYS.theme, JSON.stringify(settings));
  } catch (e) {
    console.warn('Failed to save theme settings:', e);
  }
}

export interface ServerTheme {
  theme_id?: string | null;
  custom_accent?: string | null;
}

export function mergeServerTheme(local: ThemeSettings, server: ServerTheme): ThemeSettings {
  if (!server.theme_id) return local;
  const knownPreset = THEME_PRESETS.some((t) => t.id === server.theme_id);
  const knownCustom = (local.customThemes ?? []).some((t) => t.id === server.theme_id);
  const nextId =
    knownPreset || knownCustom || server.theme_id === 'custom'
      ? server.theme_id
      : local.selectedThemeId;
  return {
    ...local,
    selectedThemeId: nextId,
    customAccent: server.custom_accent || null,
  };
}

export function applyThemeSettings(
  settings: ThemeSettings,
  storage: PreferenceStorage = browserStorage
): VeronTheme {
  const resolved = resolveTheme(settings);
  applyThemeToDOM(resolved);
  saveThemeSettings(settings, storage);
  return resolved;
}

/**
 * Build a resolved VeronTheme from a saved custom theme record (used for previews).
 */
export function resolveSavedCustomTheme(saved: SavedCustomTheme): VeronTheme {
  const palette = generateCustomTheme(saved.accent, saved.bgCanvas, saved.bgCard, {
    id: saved.id,
    name: saved.name,
    textPrimary: saved.textPrimary,
  });
  return {
    ...palette,
    xterm: { ...palette.xterm, background: palette.bgCard },
  };
}

/**
 * Resolve a preset into a full VeronTheme (used for previews).
 */
export function resolvePresetTheme(preset: VeronPreset): VeronTheme {
  return {
    ...preset,
    xterm: { ...preset.xterm, background: preset.bgCard },
  };
}

const themeCache = new Map<string, VeronTheme>();

function computeTheme(settings: ThemeSettings): VeronTheme {
  const savedCustom = (settings.customThemes ?? []).find(
    (t) => t.id === settings.selectedThemeId
  );
  const preset =
    THEME_PRESETS.find((t) => t.id === settings.selectedThemeId) || THEME_PRESETS[0];

  const base: VeronPreset = savedCustom
    ? generateCustomTheme(savedCustom.accent, savedCustom.bgCanvas, savedCustom.bgCard, {
        id: savedCustom.id,
        name: savedCustom.name,
        textPrimary: savedCustom.textPrimary,
      })
    : preset;

  const hasCustomOverride = Boolean(
    settings.customAccent ||
      settings.customBg ||
      settings.customCard ||
      settings.selectedThemeId === 'custom'
  );

  const palette: VeronPreset = hasCustomOverride
    ? generateCustomTheme(
        settings.customAccent || base.accent,
        settings.customBg || base.bgCanvas,
        settings.customCard || base.bgCard
      )
    : base;

  return {
    ...palette,
    xterm: { ...palette.xterm, background: palette.bgCard },
  };
}

export function resolveTheme(settings: ThemeSettings): VeronTheme {
  const saved = (settings.customThemes ?? []).find(
    (t) => t.id === settings.selectedThemeId
  );
  const key = [
    settings.selectedThemeId,
    settings.customAccent ?? '',
    settings.customBg ?? '',
    settings.customCard ?? '',
    saved ? `${saved.name}:${saved.accent}:${saved.bgCanvas}:${saved.bgCard}:${saved.textPrimary ?? ''}` : '',
  ].join('|');

  const cached = themeCache.get(key);
  if (cached) return cached;

  const resolved = computeTheme(settings);
  themeCache.set(key, resolved);
  return resolved;
}

/**
 * Apply the theme properties to document root DOM (:root).
 */
export function applyThemeToDOM(theme: VeronTheme): void {
  const root = document.documentElement;
  const set = (name: string, value: string) => root.style.setProperty(name, value);

  /* --- Palette (per theme) --- */
  set('--veron-accent', theme.accent);
  set('--veron-accent-hover', theme.accentHover);
  set('--veron-accent-dim', theme.accentMuted);
  set('--veron-accent-glow', theme.accentGlow);
  set('--veron-accent-fg', theme.accentFg);

  set('--veron-bg', theme.bgCanvas);
  set('--veron-sidebar', theme.bgSidebar);
  set('--veron-card', theme.bgCard);
  set('--veron-card-header', theme.bgCardHeader);
  set('--veron-elevated', theme.bgElevated);
  set('--veron-terminal-bg', theme.xterm.background);

  set('--veron-border', theme.borderSubtle);
  set('--veron-border-subtle', theme.borderSubtle);
  set('--veron-border-accent', theme.borderAccent);

  set('--veron-text', theme.textPrimary);
  set('--veron-text-muted', theme.textMuted);
  set('--veron-text-faint', withAlpha(theme.textPrimary, 0.38));

  /* --- Interface chrome (mode-wide) --- */
  const m = theme.modeTokens;
  set('--veron-overlay', m.overlay);
  set('--veron-control', m.control);
  set('--veron-control-hover', m.controlHover);
  set('--veron-hover', m.hover);
  set('--veron-border-strong', m.borderStrong);
  set('--veron-danger', m.danger);
  set('--veron-danger-soft', m.dangerSoft);
  set('--veron-success', m.success);
  set('--veron-warning', m.warning);
  set('--veron-shadow-color', m.shadow);

  root.style.colorScheme = theme.isLight ? 'light' : 'dark';
  root.classList.toggle('dark', !theme.isLight);
}
