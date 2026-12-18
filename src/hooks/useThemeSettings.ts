import { useState, useCallback, useRef } from 'react';
import {
  loadThemeSettings,
  resolveTheme,
  applyThemeToDOM,
  applyThemeSettings,
  mergeServerTheme,
  ServerTheme,
  ThemeSettings,
  SavedCustomTheme,
  VeronTheme,
  DEFAULT_THEME_ID,
  DEFAULT_FONT_FAMILY,
  DEFAULT_FONT_SIZE,
  DEFAULT_LINE_HEIGHT,
} from '../services/theme';
import { buildAgyThemeFile } from '../services/agyTheme';
import { loadAgyThemeSyncEnabled } from '../services/preferences';
import { syncAgyTheme, updateSettings } from '../services/api';
import { useI18n } from '../i18n';
import { useLatest } from './useLatest';

export function useThemeSettings(showToast: (msg: string) => void) {
  const { t, interpolate } = useI18n();
  const [themeSettings, setThemeSettings] = useState<ThemeSettings>(() => {
    const initial = loadThemeSettings();
    const resolved = resolveTheme(initial);
    applyThemeToDOM(resolved);
    return initial;
  });

  const activeTheme = resolveTheme(themeSettings);
  const themeSettingsRef = useLatest(themeSettings);
  const agySyncTimerRef = useRef<number | null>(null);

  const scheduleAgyThemeSync = useCallback((resolved: VeronTheme) => {
    if (!loadAgyThemeSyncEnabled()) return;
    if (agySyncTimerRef.current !== null) {
      window.clearTimeout(agySyncTimerRef.current);
    }
    agySyncTimerRef.current = window.setTimeout(() => {
      agySyncTimerRef.current = null;
      syncAgyTheme(buildAgyThemeFile(resolved), {
        setActiveScheme: false,
        syncLocal: true,
        syncServers: true,
      }).catch(() => {});
    }, 250);
  }, []);

  const commitTheme = useCallback((next: ThemeSettings) => {
    const resolved = applyThemeSettings(next);
    setThemeSettings(next);
    scheduleAgyThemeSync(resolved);
    return resolved;
  }, [scheduleAgyThemeSync]);

  const syncFromServer = useCallback((server: ServerTheme) => {
    const current = themeSettingsRef.current;
    const merged = mergeServerTheme(current, server);
    if (
      merged.selectedThemeId === current.selectedThemeId &&
      merged.customAccent === current.customAccent
    ) {
      return;
    }
    applyThemeSettings(merged);
    setThemeSettings(merged);
  }, [themeSettingsRef]);

  const handleSelectTheme = (themeId: string) => {
    const next: ThemeSettings = {
      ...themeSettings,
      selectedThemeId: themeId,
      customAccent: null,
      customBg: null,
      customCard: null,
    };
    const resolved = commitTheme(next);
    updateSettings({
      theme_id: next.selectedThemeId,
      custom_accent: '',
    }).catch(() => {});
    showToast(interpolate(t.toasts.themeSelected, { name: resolved.name }));
  };

  const handleSaveCustomTheme = (theme: Omit<SavedCustomTheme, 'id'> & { id?: string }) => {
    const existing = themeSettings.customThemes ?? [];
    const id = theme.id && existing.some((item) => item.id === theme.id)
      ? theme.id
      : `user-${Date.now()}`;
    const saved: SavedCustomTheme = {
      id,
      name: theme.name.trim() || 'Custom Theme',
      accent: theme.accent,
      bgCanvas: theme.bgCanvas,
      bgCard: theme.bgCard,
      textPrimary: theme.textPrimary || null,
    };
    const nextList = existing.some((item) => item.id === id)
      ? existing.map((item) => (item.id === id ? saved : item))
      : [...existing, saved];

    const next: ThemeSettings = {
      ...themeSettings,
      selectedThemeId: saved.id,
      customAccent: null,
      customBg: null,
      customCard: null,
      customThemes: nextList,
    };
    commitTheme(next);
    showToast(interpolate(t.toasts.themeSaved, { name: saved.name }));
    return saved;
  };

  const handleDeleteCustomTheme = (themeId: string) => {
    const existing = themeSettings.customThemes ?? [];
    const target = existing.find((item) => item.id === themeId);
    if (!target) return;
    const nextList = existing.filter((item) => item.id !== themeId);
    const nextSelected =
      themeSettings.selectedThemeId === themeId
        ? DEFAULT_THEME_ID
        : themeSettings.selectedThemeId;
    const next: ThemeSettings = {
      ...themeSettings,
      selectedThemeId: nextSelected,
      customThemes: nextList,
    };
    commitTheme(next);
    showToast(interpolate(t.toasts.themeDeleted, { name: target.name }));
  };

  const handleSetCustomAccent = (customAccent: string | null) => {
    const next: ThemeSettings = {
      ...themeSettings,
      selectedThemeId: customAccent
        ? 'custom'
        : themeSettings.selectedThemeId === 'custom'
          ? DEFAULT_THEME_ID
          : themeSettings.selectedThemeId,
      customAccent,
    };
    commitTheme(next);
    updateSettings({
      theme_id: next.selectedThemeId,
      custom_accent: customAccent || '',
    }).catch(() => {});
    showToast(
      customAccent
        ? interpolate(t.toasts.accentSet, { color: customAccent.toUpperCase() })
        : t.toasts.accentReset
    );
  };

  const handleSetFontSize = (fontSize: number) => {
    commitTheme({ ...themeSettings, fontSize });
  };

  const handleSetLineHeight = (lineHeight: number) => {
    commitTheme({ ...themeSettings, lineHeight });
  };

  const handleResetTypography = () => {
    commitTheme({
      ...themeSettings,
      fontFamily: DEFAULT_FONT_FAMILY,
      fontSize: DEFAULT_FONT_SIZE,
      lineHeight: DEFAULT_LINE_HEIGHT,
    });
    showToast(t.toasts.typographyReset);
  };

  const handleSetCustomBg = (customBg: string | null) => {
    const next: ThemeSettings = {
      ...themeSettings,
      selectedThemeId: customBg
        ? 'custom'
        : themeSettings.customAccent || themeSettings.customCard
          ? 'custom'
          : themeSettings.selectedThemeId,
      customBg,
    };
    commitTheme(next);
    showToast(
      customBg
        ? interpolate(t.toasts.backgroundSet, { color: customBg.toUpperCase() })
        : t.toasts.backgroundReset
    );
  };

  const handleSetCustomCard = (customCard: string | null) => {
    const next: ThemeSettings = {
      ...themeSettings,
      selectedThemeId: customCard
        ? 'custom'
        : themeSettings.customAccent || themeSettings.customBg
          ? 'custom'
          : themeSettings.selectedThemeId,
      customCard,
    };
    commitTheme(next);
    showToast(
      customCard
        ? interpolate(t.toasts.surfaceSet, { color: customCard.toUpperCase() })
        : t.toasts.surfaceReset
    );
  };

  const handleResetColors = () => {
    commitTheme({
      ...themeSettings,
      selectedThemeId: DEFAULT_THEME_ID,
      customAccent: null,
      customBg: null,
      customCard: null,
    });
    showToast(t.toasts.colorsReset);
  };

  return {
    themeSettings,
    activeTheme,
    syncFromServer,
    handleSelectTheme,
    handleSaveCustomTheme,
    handleDeleteCustomTheme,
    handleSetCustomAccent,
    handleSetCustomBg,
    handleSetCustomCard,
    handleResetColors,
    handleSetFontSize,
    handleSetLineHeight,
    handleResetTypography,
  };
}
