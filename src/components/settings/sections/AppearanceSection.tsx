import React, { useState, useMemo } from 'react';
import { Palette, RotateCcw, Type, Plus, Save, Sparkles, RefreshCw } from 'lucide-react';
import { SettingCard } from '../ui/SettingCard';
import { SettingRow } from '../ui/SettingRow';
import { SettingToggle } from '../ui/SettingToggle';
import { ThemePreviewCard } from './ThemePreviewCard';
import {
  VeronTheme,
  ThemeSettings,
  SavedCustomTheme,
  THEME_PRESETS,
  BRAND_PALETTE,
  QUICK_ACCENT_SWATCHES,
  QUICK_BG_SWATCHES,
  QUICK_SURFACE_SWATCHES,
  DEFAULT_FONT_SIZE,
  DEFAULT_LINE_HEIGHT,
  generateCustomTheme,
  resolvePresetTheme,
  resolveSavedCustomTheme,
} from '../../../services/theme';
import { buildAgyThemeFile } from '../../../services/agyTheme';
import { loadAgyThemeSyncEnabled, saveAgyThemeSyncEnabled } from '../../../services/preferences';
import { syncAgyTheme } from '../../../services/api';
import { useI18n } from '../../../i18n';

interface AppearanceSectionProps {
  activeTheme?: VeronTheme;
  themeSettings?: ThemeSettings;
  onSelectTheme?: (themeId: string) => void;
  onSaveCustomTheme?: (theme: Omit<SavedCustomTheme, 'id'> & { id?: string }) => void;
  onDeleteCustomTheme?: (themeId: string) => void;
  onSetFontSize?: (fontSize: number) => void;
  onSetLineHeight?: (lineHeight: number) => void;
  onResetTypography?: () => void;
}

const HEX_RE = /^#[0-9A-Fa-f]{6}$/;

function normalizeHex(raw: string): string {
  const trimmed = raw.trim();
  return trimmed.startsWith('#') ? trimmed : `#${trimmed}`;
}

export const AppearanceSection: React.FC<AppearanceSectionProps> = ({
  activeTheme,
  themeSettings,
  onSelectTheme,
  onSaveCustomTheme,
  onDeleteCustomTheme,
  onSetFontSize,
  onSetLineHeight,
  onResetTypography,
}) => {
  const { t, interpolate } = useI18n();
  const ap = t.settings.appearance;

  const [agySyncEnabled, setAgySyncEnabled] = useState<boolean>(() => loadAgyThemeSyncEnabled());
  const [agySyncBusy, setAgySyncBusy] = useState<boolean>(false);
  const [agySyncStatus, setAgySyncStatus] = useState<string | null>(null);
  const [agySyncError, setAgySyncError] = useState<boolean>(false);

  const runAgySync = async (setActiveScheme: boolean) => {
    if (!activeTheme || agySyncBusy) return;
    setAgySyncBusy(true);
    setAgySyncError(false);
    try {
      const res = await syncAgyTheme(buildAgyThemeFile(activeTheme), {
        setActiveScheme,
        syncLocal: true,
        syncServers: true,
      });
      if (res.synced_count > 0) {
        setAgySyncStatus(interpolate(ap.agySyncDone, { count: res.synced_count }));
      } else {
        setAgySyncStatus(ap.agySyncNoneFound);
      }
    } catch (e: unknown) {
      const msg = e instanceof Error ? e.message : String(e);
      setAgySyncError(true);
      setAgySyncStatus(interpolate(ap.agySyncFailed, { error: msg }));
    } finally {
      setAgySyncBusy(false);
    }
  };

  const handleToggleAgySync = (next: boolean) => {
    setAgySyncEnabled(next);
    saveAgyThemeSyncEnabled(next);
    if (next) {
      runAgySync(true).catch(() => {});
    }
  };

  const [editingId, setEditingId] = useState<string | null>(null);
  const [draftName, setDraftName] = useState<string>('');
  const [draftAccent, setDraftAccent] = useState<string>(
    activeTheme?.accent || BRAND_PALETTE.orange
  );
  const [draftBg, setDraftBg] = useState<string>(
    activeTheme?.bgCanvas || BRAND_PALETTE.dark
  );
  const [draftCard, setDraftCard] = useState<string>(
    activeTheme?.bgCard || '#1c1c1a'
  );
  const [draftText, setDraftText] = useState<string>('');

  const savedThemes = themeSettings?.customThemes ?? [];
  const currentFontSize = themeSettings?.fontSize ?? DEFAULT_FONT_SIZE;
  const currentLineHeight = themeSettings?.lineHeight ?? DEFAULT_LINE_HEIGHT;
  const hasCustomTypography =
    currentFontSize !== DEFAULT_FONT_SIZE ||
    currentLineHeight !== DEFAULT_LINE_HEIGHT;

  const previewTheme: VeronTheme = useMemo(() => {
    const preset = generateCustomTheme(
      HEX_RE.test(draftAccent) ? draftAccent : BRAND_PALETTE.orange,
      HEX_RE.test(draftBg) ? draftBg : BRAND_PALETTE.dark,
      HEX_RE.test(draftCard) ? draftCard : '#1c1c1a',
      {
        id: editingId || 'draft',
        name: draftName.trim() || ap.untitledTheme,
        textPrimary: HEX_RE.test(draftText) ? draftText : null,
      }
    );
    return {
      ...preset,
      xterm: { ...preset.xterm, background: preset.bgCard },
    };
  }, [draftAccent, draftBg, draftCard, draftText, draftName, editingId, ap.untitledTheme]);

  const previewLabels = {
    primaryBtn: ap.previewPrimaryBtn,
    secondaryBtn: ap.previewSecondaryBtn,
    statusOk: ap.previewStatus,
    inputPlaceholder: ap.previewInput,
    edit: ap.editTheme,
    delete: t.common.delete,
  };

  const handleLoadForEdit = (saved: SavedCustomTheme) => {
    setEditingId(saved.id);
    setDraftName(saved.name);
    setDraftAccent(saved.accent);
    setDraftBg(saved.bgCanvas);
    setDraftCard(saved.bgCard);
    setDraftText(saved.textPrimary || '');
  };

  const handleResetBuilder = () => {
    setEditingId(null);
    setDraftName('');
    setDraftAccent(BRAND_PALETTE.orange);
    setDraftBg(BRAND_PALETTE.dark);
    setDraftCard('#1c1c1a');
    setDraftText('');
  };

  const handleSave = () => {
    if (!onSaveCustomTheme) return;
    onSaveCustomTheme({
      id: editingId || undefined,
      name: draftName.trim() || ap.untitledTheme,
      accent: HEX_RE.test(draftAccent) ? draftAccent : BRAND_PALETTE.orange,
      bgCanvas: HEX_RE.test(draftBg) ? draftBg : BRAND_PALETTE.dark,
      bgCard: HEX_RE.test(draftCard) ? draftCard : '#1c1c1a',
      textPrimary: HEX_RE.test(draftText) ? draftText : null,
    });
    setEditingId(null);
    setDraftName('');
  };

  const getPresetMeta = (id: string) => {
    if (id === 'brand-dark') {
      return { title: ap.themeBrandDarkName, desc: ap.themeBrandDarkDesc };
    }
    return { title: ap.themeBrandLightName, desc: ap.themeBrandLightDesc };
  };

  return (
    <div className="flex flex-col gap-5 animate-fade-in">
      {/* 1. Brand Palette Presets */}
      <SettingCard
        icon={<Palette className="w-4 h-4" />}
        title={ap.themesTitle}
        description={ap.themesDesc}
      >
        <div className="grid grid-cols-1 md:grid-cols-2 gap-3 pt-1">
          {THEME_PRESETS.map((preset) => {
            const resolved = resolvePresetTheme(preset);
            const meta = getPresetMeta(preset.id);
            const isSelected = themeSettings?.selectedThemeId === preset.id;
            return (
              <ThemePreviewCard
                key={preset.id}
                theme={resolved}
                title={meta.title}
                subtitle={meta.desc}
                isSelected={isSelected}
                onSelect={() => onSelectTheme?.(preset.id)}
                labels={previewLabels}
              />
            );
          })}
        </div>
      </SettingCard>

      {/* 2. Saved Custom Themes */}
      {savedThemes.length > 0 && (
        <SettingCard
          icon={<Sparkles className="w-4 h-4" />}
          title={ap.savedThemesTitle}
          description={ap.savedThemesDesc}
        >
          <div className="grid grid-cols-1 md:grid-cols-2 gap-3 pt-1">
            {savedThemes.map((saved) => {
              const resolved = resolveSavedCustomTheme(saved);
              const isSelected = themeSettings?.selectedThemeId === saved.id;
              return (
                <ThemePreviewCard
                  key={saved.id}
                  theme={resolved}
                  title={saved.name}
                  subtitle={`${saved.bgCanvas.toUpperCase()} · ${saved.accent.toUpperCase()}`}
                  isSelected={isSelected}
                  onSelect={() => onSelectTheme?.(saved.id)}
                  onEdit={() => handleLoadForEdit(saved)}
                  onDelete={() => onDeleteCustomTheme?.(saved.id)}
                  labels={previewLabels}
                />
              );
            })}
          </div>
        </SettingCard>
      )}

      {/* 3. Custom Theme Builder with Live Component Preview */}
      <SettingCard
        icon={<Plus className="w-4 h-4" />}
        title={editingId ? ap.editThemeTitle : ap.createThemeTitle}
        description={ap.createThemeDesc}
        badge={
          editingId ? (
            <button
              type="button"
              onClick={handleResetBuilder}
              className="flex items-center gap-1 text-[11px] text-veron-muted hover:text-accent transition-colors cursor-pointer"
            >
              <RotateCcw className="w-3 h-3" />
              <span>{t.common.cancel}</span>
            </button>
          ) : undefined
        }
      >
        <div className="grid grid-cols-1 lg:grid-cols-2 gap-4 pt-1 items-start">
          {/* Controls */}
          <div className="flex flex-col gap-3">
            <div>
              <label className="text-[11px] font-medium text-veron-muted mb-1 block">
                {ap.themeNameLabel}
              </label>
              <input
                type="text"
                value={draftName}
                onChange={(e) => setDraftName(e.target.value)}
                placeholder={ap.themeNamePlaceholder}
                maxLength={36}
                className="w-full px-3 py-2 rounded-lg bg-veron-elevated border border-veron-border text-veron-text text-xs focus:outline-none focus:border-accent"
              />
            </div>

            {/* Color pickers */}
            <div className="grid grid-cols-2 gap-2.5">
              {[
                { label: ap.accentColorLabel, value: draftAccent, set: setDraftAccent, fallback: BRAND_PALETTE.orange },
                { label: ap.bgColorLabel, value: draftBg, set: setDraftBg, fallback: BRAND_PALETTE.dark },
                { label: ap.surfaceColorLabel, value: draftCard, set: setDraftCard, fallback: '#1c1c1a' },
                { label: ap.textColorLabel, value: draftText, set: setDraftText, fallback: previewTheme.textPrimary },
              ].map((field) => (
                <div key={field.label}>
                  <label className="text-[10px] font-medium text-veron-muted mb-1 block">
                    {field.label}
                  </label>
                  <div className="flex items-center gap-1.5">
                    <input
                      type="color"
                      value={HEX_RE.test(field.value) ? field.value : field.fallback}
                      onChange={(e) => field.set(e.target.value)}
                      className="w-8 h-8 rounded-lg border border-veron-border cursor-pointer bg-transparent p-0.5 shrink-0"
                    />
                    <input
                      type="text"
                      value={field.value}
                      onChange={(e) => field.set(e.target.value ? normalizeHex(e.target.value) : '')}
                      placeholder={field.fallback}
                      maxLength={7}
                      className="w-full px-2 py-1.5 rounded-lg bg-veron-elevated border border-veron-border text-veron-text text-[11px] font-mono uppercase focus:outline-none focus:border-accent"
                    />
                  </div>
                </div>
              ))}
            </div>

            {/* Brand quick swatches */}
            <div className="flex flex-wrap gap-1.5 pt-0.5">
              {QUICK_ACCENT_SWATCHES.map((s) => (
                <button
                  key={`a-${s.hex}`}
                  type="button"
                  onClick={() => setDraftAccent(s.hex)}
                  title={s.name}
                  className="flex items-center gap-1 px-2 py-1 rounded-md border border-veron-border bg-veron-elevated hover:border-veron-borderHover text-[10px] text-veron-muted hover:text-veron-text transition-colors cursor-pointer"
                >
                  <span className="w-2.5 h-2.5 rounded-full" style={{ backgroundColor: s.hex }} />
                  <span>{s.name}</span>
                </button>
              ))}
              {QUICK_BG_SWATCHES.slice(0, 2).map((s) => (
                <button
                  key={`b-${s.hex}`}
                  type="button"
                  onClick={() => {
                    setDraftBg(s.hex);
                    setDraftCard(s.hex === BRAND_PALETTE.light ? QUICK_SURFACE_SWATCHES[1].hex : QUICK_SURFACE_SWATCHES[0].hex);
                    setDraftText('');
                  }}
                  title={s.name}
                  className="flex items-center gap-1 px-2 py-1 rounded-md border border-veron-border bg-veron-elevated hover:border-veron-borderHover text-[10px] text-veron-muted hover:text-veron-text transition-colors cursor-pointer"
                >
                  <span className="w-2.5 h-2.5 rounded-full border border-veron-borderStrong" style={{ backgroundColor: s.hex }} />
                  <span>{s.name}</span>
                </button>
              ))}
            </div>

            <div className="flex items-center gap-2 pt-1">
              <button
                type="button"
                onClick={handleSave}
                className="flex items-center gap-1.5 px-3.5 py-2 rounded-xl bg-accent hover:bg-accent-hover text-accent-fg text-xs font-semibold shadow-sm transition-all press-scale cursor-pointer"
              >
                <Save className="w-3.5 h-3.5" />
                <span>{editingId ? ap.updateThemeBtn : ap.saveThemeBtn}</span>
              </button>
              <button
                type="button"
                onClick={handleResetBuilder}
                className="flex items-center gap-1.5 px-3 py-2 rounded-xl bg-veron-elevated hover:bg-veron-controlHover text-veron-muted hover:text-veron-text border border-veron-border text-xs font-medium transition-colors cursor-pointer"
              >
                <RotateCcw className="w-3.5 h-3.5" />
                <span>{ap.resetColors}</span>
              </button>
            </div>
          </div>

          {/* Live Component Preview */}
          <div className="flex flex-col gap-1.5">
            <div className="text-[11px] font-medium text-veron-muted">
              {ap.livePreviewLabel}
            </div>
            <ThemePreviewCard
              theme={previewTheme}
              title={draftName.trim() || ap.untitledTheme}
              subtitle={`${previewTheme.bgCanvas.toUpperCase()} · ${previewTheme.accent.toUpperCase()}`}
              labels={previewLabels}
            />
          </div>
        </div>
      </SettingCard>

      {/* 4. Typography & Terminal Layout Settings */}
      <SettingCard
        icon={<Type className="w-4 h-4" />}
        title={ap.typographyTitle}
        description={ap.typographyDesc}
        badge={
          hasCustomTypography ? (
            <button
              type="button"
              onClick={() => onResetTypography?.()}
              className="flex items-center gap-1 text-[11px] text-veron-muted hover:text-accent transition-colors cursor-pointer"
            >
              <RotateCcw className="w-3 h-3" />
              <span>{ap.resetTypography}</span>
            </button>
          ) : undefined
        }
      >
        <div className="rounded-xl bg-veron-elevated/40 border border-veron-border px-4 overflow-hidden">
          <SettingRow label={ap.fontSizeLabel} description={ap.fontSizeDesc}>
            <div className="flex items-center gap-3">
              <div className="hidden sm:flex items-center gap-1">
                {[11, 12, 13, 14, 16, 18].map((size) => (
                  <button
                    key={size}
                    type="button"
                    onClick={() => onSetFontSize?.(size)}
                    className={`px-2 py-0.5 rounded text-[11px] font-mono transition-all ${
                      currentFontSize === size
                        ? 'bg-accent text-accent-fg font-bold'
                        : 'bg-veron-elevated text-veron-muted hover:text-veron-text border border-veron-borderSubtle'
                    }`}
                  >
                    {size}
                  </button>
                ))}
              </div>
              <input
                type="range"
                min="10"
                max="24"
                step="1"
                value={currentFontSize}
                onChange={(e) => onSetFontSize?.(parseInt(e.target.value, 10))}
                className="w-28 sm:w-32 accent-accent cursor-pointer"
              />
              <span className="w-12 text-right font-mono text-xs font-semibold text-accent">
                {currentFontSize}px
              </span>
            </div>
          </SettingRow>

          <SettingRow label={ap.lineHeightLabel} description={ap.lineHeightDesc}>
            <div className="flex items-center gap-3">
              <div className="hidden sm:flex items-center gap-1">
                {[1.1, 1.2, 1.25, 1.35, 1.5].map((lh) => (
                  <button
                    key={lh}
                    type="button"
                    onClick={() => onSetLineHeight?.(lh)}
                    className={`px-2 py-0.5 rounded text-[11px] font-mono transition-all ${
                      Math.abs(currentLineHeight - lh) < 0.01
                        ? 'bg-accent text-accent-fg font-bold'
                        : 'bg-veron-elevated text-veron-muted hover:text-veron-text border border-veron-borderSubtle'
                    }`}
                  >
                    {lh}
                  </button>
                ))}
              </div>
              <input
                type="range"
                min="1.0"
                max="2.0"
                step="0.05"
                value={currentLineHeight}
                onChange={(e) => onSetLineHeight?.(parseFloat(e.target.value))}
                className="w-28 sm:w-32 accent-accent cursor-pointer"
              />
              <span className="w-12 text-right font-mono text-xs font-semibold text-accent">
                {currentLineHeight.toFixed(2)}
              </span>
            </div>
          </SettingRow>
        </div>
      </SettingCard>

      {/* 5. AGY CLI Live Theme Sync */}
      <SettingCard
        icon={<RefreshCw className="w-4 h-4" />}
        title={ap.agySyncTitle}
        description={ap.agySyncDesc}
      >
        <div className="flex flex-col gap-3">
          <SettingRow label={ap.agySyncToggleLabel} description={ap.agySyncToggleDesc}>
            <div className="flex items-center gap-2.5">
              <button
                type="button"
                disabled={agySyncBusy || !activeTheme}
                onClick={() => runAgySync(true)}
                className="flex items-center gap-1.5 px-2.5 py-1 rounded-lg text-[11px] font-medium bg-veron-control hover:bg-veron-controlHover border border-veron-border text-veron-text disabled:opacity-40 transition-colors"
              >
                <RefreshCw className={`w-3 h-3 ${agySyncBusy ? 'animate-spin text-accent' : ''}`} />
                <span>{agySyncBusy ? ap.agySyncing : ap.agySyncNow}</span>
              </button>
              <SettingToggle
                checked={agySyncEnabled}
                onChange={handleToggleAgySync}
                label={ap.agySyncToggleLabel}
              />
            </div>
          </SettingRow>
          {agySyncStatus && (
            <p
              className={`text-[11px] ${
                agySyncError ? 'text-veron-danger' : 'text-veron-muted'
              }`}
            >
              {agySyncStatus}
            </p>
          )}
        </div>
      </SettingCard>
    </div>
  );
};
