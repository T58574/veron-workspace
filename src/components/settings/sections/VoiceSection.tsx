import React, { useCallback, useEffect, useRef, useState } from 'react';
import {
  AlertCircle,
  Check,
  CheckCircle2,
  ChevronDown,
  Download,
  Keyboard,
  Loader2,
  Mic,
  Package,
  RefreshCw,
  Trash2,
} from 'lucide-react';
import { SettingCard } from '../ui/SettingCard';
import { SettingRow } from '../ui/SettingRow';
import { SettingToggle } from '../ui/SettingToggle';
import { useI18n } from '../../../i18n';
import {
  VoiceStatusResponse,
  UpdateVoiceSettingsPayload,
  deleteVoiceModel,
  downloadVoiceModel,
  fetchVoiceStatus,
  updateVoiceSettings,
} from '../../../services/api';

export interface VoiceSectionProps {
  onToast?: (message: string) => void;
}

const HOTKEY_PRESETS = ['RightCtrl', 'F8', 'Ctrl+Space', 'Alt+V', 'Ctrl+Shift+Space'];

interface ModelPackMeta {
  id: string;
  label: string;
  detail: string;
  sizeHint?: string;
}

const MODEL_PACKS: ModelPackMeta[] = [
  { id: 'en-ru-uk', label: 'EN · RU · UK', detail: 'English, Русский, Українська', sizeHint: '~36 MB' },
  { id: 'en-es-it-pt', label: 'EN · ES · IT · PT', detail: 'English, Español, Italiano, Português', sizeHint: '~35 MB' },
  { id: 'fr-de', label: 'FR · DE', detail: 'Français, Deutsch', sizeHint: '~34 MB' },
  { id: 'pl-cs-sk', label: 'PL · CS · SK', detail: 'Polski, Čeština, Slovenčina' },
  { id: 'bg-sr-hr-bs-sl-mk', label: 'South Slavic', detail: 'BG, SR, HR, BS, SL, MK' },
  { id: 'nl-sv-no-da-is-af', label: 'Nordic & Dutch', detail: 'NL, SV, NO, DA, IS, AF' },
  { id: 'tr-az', label: 'TR · AZ', detail: 'Türkçe, Azərbaycan' },
  { id: 'ja', label: 'JA', detail: '日本語 (Japanese)' },
  { id: 'ko', label: 'KO', detail: '한국어 (Korean)' },
  { id: 'zh', label: 'ZH', detail: '中文 (Chinese)' },
];

const LANG_META: Record<string, { code: string; native: string }> = {
  en: { code: 'EN', native: 'English' },
  ru: { code: 'RU', native: 'Русский' },
  uk: { code: 'UK', native: 'Українська' },
  es: { code: 'ES', native: 'Español' },
  it: { code: 'IT', native: 'Italiano' },
  pt: { code: 'PT', native: 'Português' },
  fr: { code: 'FR', native: 'Français' },
  de: { code: 'DE', native: 'Deutsch' },
  pl: { code: 'PL', native: 'Polski' },
  cs: { code: 'CS', native: 'Čeština' },
  sk: { code: 'SK', native: 'Slovenčina' },
  bg: { code: 'BG', native: 'Български' },
  sr: { code: 'SR', native: 'Српски' },
  hr: { code: 'HR', native: 'Hrvatski' },
  bs: { code: 'BS', native: 'Bosanski' },
  sl: { code: 'SL', native: 'Slovenščina' },
  mk: { code: 'MK', native: 'Македонски' },
  nl: { code: 'NL', native: 'Nederlands' },
  sv: { code: 'SV', native: 'Svenska' },
  no: { code: 'NO', native: 'Norsk' },
  da: { code: 'DA', native: 'Dansk' },
  is: { code: 'IS', native: 'Íslenska' },
  af: { code: 'AF', native: 'Afrikaans' },
  tr: { code: 'TR', native: 'Türkçe' },
  az: { code: 'AZ', native: 'Azərbaycan' },
  ja: { code: 'JA', native: '日本語' },
  ko: { code: 'KO', native: '한국어' },
  zh: { code: 'ZH', native: '中文' },
};

interface DropdownOption {
  value: string;
  label: string;
  sublabel?: string;
  meta?: string;
}

interface VoiceDropdownProps {
  value: string;
  options: DropdownOption[];
  disabled?: boolean;
  onChange: (value: string) => void;
  minWidthClass?: string;
}

const VoiceDropdown: React.FC<VoiceDropdownProps> = ({
  value,
  options,
  disabled = false,
  onChange,
  minWidthClass = 'min-w-56',
}) => {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const handleOutside = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const handleKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false);
    };
    document.addEventListener('mousedown', handleOutside);
    document.addEventListener('keydown', handleKey);
    return () => {
      document.removeEventListener('mousedown', handleOutside);
      document.removeEventListener('keydown', handleKey);
    };
  }, [open]);

  const current = options.find((o) => o.value === value) ?? options[0];

  return (
    <div ref={rootRef} className={`relative ${minWidthClass} max-w-72`}>
      <button
        type="button"
        disabled={disabled}
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
        className={`w-full h-9 px-3 rounded-xl flex items-center justify-between gap-2 text-left text-xs border transition-colors cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed ${
          open
            ? 'bg-veron-controlHover border-accent/50 text-veron-text'
            : 'bg-veron-control hover:bg-veron-controlHover border-veron-border text-veron-text'
        }`}
      >
        <span className="truncate font-medium">{current?.label ?? value}</span>
        <ChevronDown
          className={`w-3.5 h-3.5 text-veron-muted shrink-0 transition-transform duration-150 ${
            open ? 'rotate-180 text-accent' : ''
          }`}
        />
      </button>

      {open && (
        <div
          role="listbox"
          className="absolute right-0 top-full mt-1.5 z-50 w-72 max-w-[85vw] max-h-64 overflow-y-auto custom-scrollbar rounded-xl bg-veron-elevated border border-veron-borderStrong shadow-pop p-1.5 animate-dropdown-in"
        >
          {options.map((opt) => {
            const selected = opt.value === value;
            return (
              <button
                key={opt.value || '__default__'}
                type="button"
                role="option"
                aria-selected={selected}
                onClick={() => {
                  setOpen(false);
                  if (opt.value !== value) {
                    onChange(opt.value);
                  }
                }}
                className={`w-full px-2.5 py-2 rounded-lg flex items-center justify-between gap-2.5 text-left transition-colors cursor-pointer ${
                  selected
                    ? 'bg-accent/15 text-veron-text'
                    : 'text-veron-muted hover:bg-veron-control hover:text-veron-text'
                }`}
              >
                <div className="min-w-0">
                  <div className="text-xs font-medium truncate flex items-center gap-1.5">
                    <span className="truncate">{opt.label}</span>
                    {opt.meta && (
                      <span className="text-[10px] font-mono text-veron-faint shrink-0">
                        {opt.meta}
                      </span>
                    )}
                  </div>
                  {opt.sublabel && (
                    <div className="text-[10px] text-veron-faint truncate mt-0.5">
                      {opt.sublabel}
                    </div>
                  )}
                </div>
                {selected && <Check className="w-3.5 h-3.5 text-accent shrink-0" />}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
};

function isStandaloneModName(name: string): boolean {
  return (
    name === 'RightCtrl' ||
    name === 'LeftCtrl' ||
    name === 'RightAlt' ||
    name === 'LeftAlt' ||
    name === 'RightShift' ||
    name === 'LeftShift'
  );
}

function parseActiveLangs(setting: string | undefined, packLangs: string[]): string[] {
  const clean = (setting ?? '').trim().toLowerCase();
  if (!clean || clean === 'auto') {
    return packLangs;
  }
  const tokens = clean
    .split(/[,\s+]+/)
    .map((s) => s.trim())
    .filter(Boolean);
  const matched = packLangs.filter((lang) => tokens.includes(lang));
  return matched.length > 0 ? matched : packLangs;
}

function formatMb(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0.0 MB';
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function mapCodeToHotkeyKey(e: KeyboardEvent): string | null {
  if (e.code === 'ControlRight') return 'RightCtrl';
  if (e.code === 'ControlLeft') return 'LeftCtrl';
  if (e.code === 'AltRight') return 'RightAlt';
  if (e.code === 'AltLeft') return 'LeftAlt';
  if (e.code === 'ShiftRight') return 'RightShift';
  if (e.code === 'ShiftLeft') return 'LeftShift';
  if (e.code === 'Space') return 'Space';
  if (e.code === 'Pause') return 'Pause';
  if (e.code === 'Insert') return 'Insert';
  if (e.code === 'CapsLock') return 'CapsLock';
  if (e.code === 'ScrollLock') return 'ScrollLock';
  if (e.code === 'Backquote') return 'Backquote';
  if (/^F([1-9]|1[0-2])$/.test(e.code)) return e.code;
  if (e.code.startsWith('Key') && e.code.length === 4) return e.code.slice(3);
  if (e.code.startsWith('Digit') && e.code.length === 6) return e.code.slice(5);
  return null;
}

export const VoiceSection: React.FC<VoiceSectionProps> = ({ onToast }) => {
  const { t } = useI18n();
  const vt = t.settings.voice;

  const [status, setStatus] = useState<VoiceStatusResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [recordingHotkey, setRecordingHotkey] = useState(false);
  const pendingStandaloneModRef = useRef<{ code: string; name: string } | null>(null);
  const heldModCountRef = useRef<number>(0);

  const loadStatus = useCallback(async () => {
    try {
      const s = await fetchVoiceStatus();
      setStatus(s);
      setError(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : vt.errorGeneric);
    } finally {
      setLoading(false);
    }
  }, [vt.errorGeneric]);

  useEffect(() => {
    let active = true;
    fetchVoiceStatus()
      .then((s) => {
        if (!active) return;
        setStatus(s);
        setError(null);
      })
      .catch((err) => {
        if (!active) return;
        setError(err instanceof Error ? err.message : vt.errorGeneric);
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [vt.errorGeneric]);

  const modelStatus = status?.model.status;
  const shouldPollFast = modelStatus === 'downloading' || modelStatus === 'loading';
  const shouldPollLive = Boolean(status?.enabled && modelStatus === 'ready');

  useEffect(() => {
    if (!shouldPollFast && !shouldPollLive) return;
    const ms = shouldPollFast ? 500 : 1500;
    const timer = setInterval(() => {
      void fetchVoiceStatus()
        .then((s) => setStatus(s))
        .catch(() => {});
    }, ms);
    return () => clearInterval(timer);
  }, [shouldPollFast, shouldPollLive]);

  const applyPatch = useCallback(
    async (patch: UpdateVoiceSettingsPayload) => {
      setBusy(true);
      try {
        const next = await updateVoiceSettings(patch);
        setStatus(next);
        setError(null);
        onToast?.(vt.savedToast);
      } catch (err) {
        setError(err instanceof Error ? err.message : vt.errorGeneric);
      } finally {
        setBusy(false);
      }
    },
    [onToast, vt.savedToast, vt.errorGeneric]
  );

  useEffect(() => {
    if (!recordingHotkey) {
      pendingStandaloneModRef.current = null;
      heldModCountRef.current = 0;
      return;
    }

    const heldCodes = new Set<string>();

    const handleKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();

      if (e.key === 'Escape') {
        pendingStandaloneModRef.current = null;
        setRecordingHotkey(false);
        return;
      }

      if (e.repeat) return;

      const main = mapCodeToHotkeyKey(e);
      if (!main) return;

      if (isStandaloneModName(main)) {
        heldCodes.add(e.code);
        heldModCountRef.current = heldCodes.size;
        if (heldCodes.size === 1) {
          pendingStandaloneModRef.current = { code: e.code, name: main };
        } else {
          pendingStandaloneModRef.current = null;
        }
        return;
      }

      pendingStandaloneModRef.current = null;
      const parts: string[] = [];
      if (e.ctrlKey) parts.push('Ctrl');
      if (e.altKey) parts.push('Alt');
      if (e.shiftKey) parts.push('Shift');
      parts.push(main);
      const spec = parts.join('+');

      setRecordingHotkey(false);
      void applyPatch({ hotkey: spec });
    };

    const handleKeyUp = (e: KeyboardEvent) => {
      const pending = pendingStandaloneModRef.current;
      if (pending && pending.code === e.code) {
        e.preventDefault();
        e.stopPropagation();
        pendingStandaloneModRef.current = null;
        heldCodes.clear();
        heldModCountRef.current = 0;
        setRecordingHotkey(false);
        void applyPatch({ hotkey: pending.name });
        return;
      }
      heldCodes.delete(e.code);
      heldModCountRef.current = heldCodes.size;
    };

    window.addEventListener('keydown', handleKeyDown, true);
    window.addEventListener('keyup', handleKeyUp, true);
    return () => {
      window.removeEventListener('keydown', handleKeyDown, true);
      window.removeEventListener('keyup', handleKeyUp, true);
    };
  }, [recordingHotkey, applyPatch]);

  const handleDownload = async () => {
    setBusy(true);
    try {
      const next = await downloadVoiceModel();
      setStatus(next);
      setError(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : vt.errorGeneric);
    } finally {
      setBusy(false);
    }
  };

  const handleDeleteModel = async () => {
    setBusy(true);
    try {
      const next = await deleteVoiceModel();
      setStatus(next);
      setError(null);
      onToast?.(vt.deletedToast);
    } catch (err) {
      setError(err instanceof Error ? err.message : vt.errorGeneric);
    } finally {
      setBusy(false);
    }
  };

  const renderBadge = (ok: boolean, label: string, warn?: boolean) => (
    <span
      className={`inline-flex items-center gap-1 px-2 py-0.5 rounded-lg text-[11px] font-medium border ${
        ok
          ? 'bg-veron-success/10 text-veron-success border-veron-success/30'
          : warn
            ? 'bg-veron-warning/10 text-veron-warning border-veron-warning/30'
            : 'bg-veron-control text-veron-muted border-veron-borderSubtle'
      }`}
    >
      {ok ? <CheckCircle2 className="w-3 h-3" /> : <AlertCircle className="w-3 h-3" />}
      {label}
    </span>
  );

  const model = status?.model;
  const isDownloading = model?.status === 'downloading';
  const isLoadingModel = model?.status === 'loading';
  const isReady = model?.status === 'ready';
  const currentPack = status?.model_pack ?? 'en-ru-uk';
  const packLangs = currentPack
    .split('-')
    .map((s) => s.trim().toLowerCase())
    .filter(Boolean);
  const activeLangs = parseActiveLangs(status?.language, packLangs);
  const showNativeLangNames = packLangs.length <= 4;

  const handleToggleLang = (lang: string) => {
    const isActive = activeLangs.includes(lang);
    let next: string[];
    if (isActive) {
      if (activeLangs.length <= 1) return; // Always keep at least one language active.
      next = activeLangs.filter((l) => l !== lang);
    } else {
      next = packLangs.filter((l) => activeLangs.includes(l) || l === lang);
    }
    // Prefer Russian first when both RU and EN are active for faster initial streaming.
    if (next.includes('ru') && next.includes('en')) {
      next = ['ru', 'en', ...next.filter((l) => l !== 'ru' && l !== 'en')];
    }
    void applyPatch({ language: next.join(',') });
  };

  const packOptions: DropdownOption[] = MODEL_PACKS.map((p) => ({
    value: p.id,
    label: p.label,
    sublabel: p.detail,
    meta: p.sizeHint,
  }));

  const deviceOptions: DropdownOption[] = [
    { value: '', label: vt.deviceDefault },
    ...(status?.devices ?? []).map((dev) => ({ value: dev, label: dev })),
  ];

  return (
    <div className="flex flex-col gap-5 animate-fade-in">
      {!loading && status && !status.platform_supported && (
        <div className="rounded-xl border border-veron-warning/30 bg-veron-warning/10 px-4 py-3 text-xs text-veron-warning flex items-center gap-2.5">
          <AlertCircle className="w-4 h-4 shrink-0" />
          <span>{vt.unsupportedBanner}</span>
        </div>
      )}

      {error && (
        <div className="rounded-xl border border-veron-danger/30 bg-veron-danger/10 px-4 py-3 text-xs text-veron-danger flex items-center justify-between gap-3">
          <span className="break-words">{error}</span>
          <button
            type="button"
            onClick={() => void loadStatus()}
            className="v-btn text-xs px-2.5 py-1 shrink-0"
          >
            <RefreshCw className="w-3 h-3" />
          </button>
        </div>
      )}

      {/* Master Enable & Automatic TinyASR Model Management */}
      <SettingCard
        icon={<Mic className="w-4 h-4" />}
        title={vt.cardTitle}
        description={vt.cardDesc}
        badge={
          status?.is_listening
            ? renderBadge(true, vt.listening)
            : isReady
              ? renderBadge(true, vt.statusReady)
              : isDownloading || isLoadingModel
                ? renderBadge(false, isLoadingModel ? vt.statusLoading : vt.statusDownloading, true)
                : model?.status === 'error'
                  ? renderBadge(false, vt.statusError, true)
                  : renderBadge(false, vt.statusNotDownloaded)
        }
      >
        <SettingRow label={vt.enableLabel} description={vt.enableDesc}>
          <SettingToggle
            checked={status?.enabled ?? false}
            onChange={(val) => void applyPatch({ enabled: val })}
            color="accent"
          />
        </SettingRow>

        <SettingRow label={vt.modelPackLabel} description={vt.modelPackDesc}>
          <VoiceDropdown
            value={currentPack}
            options={packOptions}
            disabled={busy || isDownloading || isLoadingModel}
            onChange={(nextPack) => {
              void applyPatch({
                model_pack: nextPack,
                language: nextPack === 'en-ru-uk' ? 'ru,en' : 'auto',
              });
            }}
          />
        </SettingRow>

        {/* Download / Loading progress bar */}
        {(isDownloading || isLoadingModel) && model && (
          <div className="rounded-xl border border-veron-borderSubtle bg-veron-elevated p-3 space-y-2">
            <div className="flex items-center justify-between text-xs">
              <span className="flex items-center gap-2 text-veron-text font-medium">
                <Loader2 className="w-3.5 h-3.5 animate-spin text-accent" />
                <span>
                  {isLoadingModel
                    ? vt.statusLoading
                    : `${vt.downloadingFile} ${model.current_file || model.model_pack}`}
                </span>
              </span>
              <span className="font-mono text-[11px] text-veron-muted tabular-nums">
                {isDownloading
                  ? `${formatMb(model.downloaded_bytes)} / ${formatMb(model.total_bytes)} · ${model.percent}%`
                  : '100%'}
              </span>
            </div>
            <div className="w-full h-1.5 rounded-full bg-veron-control overflow-hidden">
              <div
                className="h-full rounded-full bg-accent transition-[width] duration-200"
                style={{ width: `${Math.max(4, model.percent)}%` }}
              />
            </div>
          </div>
        )}

        {/* Model error retry */}
        {model?.status === 'error' && (
          <div className="rounded-xl border border-veron-danger/30 bg-veron-danger/10 p-3 flex items-center justify-between gap-3 text-xs text-veron-danger">
            <span className="break-words">{model.error || vt.errorGeneric}</span>
            <button
              type="button"
              disabled={busy}
              onClick={() => void handleDownload()}
              className="v-btn px-3 py-1.5 text-xs shrink-0 inline-flex items-center gap-1.5"
            >
              <Download className="w-3.5 h-3.5" />
              {vt.retryBtn}
            </button>
          </div>
        )}

        {/* Model info & actions */}
        {!isDownloading && !isLoadingModel && (
          <div className="flex flex-wrap items-center justify-between gap-2 pt-2 border-t border-veron-borderSubtle text-[11px] text-veron-muted">
            <span className="inline-flex items-center gap-1.5 font-mono">
              <Package className="w-3.5 h-3.5 text-veron-faint" />
              <span>
                TinyASR + TinyLID ({currentPack})
                {model && model.size_bytes > 0 ? ` · ${formatMb(model.size_bytes)}` : ''}
              </span>
            </span>
            <div className="flex items-center gap-2">
              {!isReady && (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void handleDownload()}
                  className="v-btn px-3 py-1 text-xs inline-flex items-center gap-1.5"
                >
                  <Download className="w-3 h-3" />
                  {vt.downloadBtn}
                </button>
              )}
              {model && model.size_bytes > 0 && (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void handleDeleteModel()}
                  className="v-btn-danger-ghost px-2.5 py-1 text-xs inline-flex items-center gap-1"
                >
                  <Trash2 className="w-3 h-3" />
                  {vt.deleteBtn}
                </button>
              )}
            </div>
          </div>
        )}
      </SettingCard>

      {/* Push-to-Talk Hotkey Card */}
      <SettingCard
        icon={<Keyboard className="w-4 h-4" />}
        title={vt.hotkeyTitle}
        description={vt.hotkeyDesc}
        badge={
          status?.hotkey_registered
            ? renderBadge(true, vt.hotkeyActive)
            : status?.hotkey_error
              ? renderBadge(false, vt.hotkeyInactive, true)
              : undefined
        }
      >
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            disabled={busy}
            onClick={() => setRecordingHotkey((v) => !v)}
            className={`px-3.5 py-2 rounded-xl text-xs font-mono font-semibold border transition-all press-scale cursor-pointer ${
              recordingHotkey
                ? 'bg-accent/20 border-accent text-accent animate-pulse'
                : 'bg-veron-elevated border-veron-border hover:border-accent text-veron-text'
            }`}
          >
            {recordingHotkey ? vt.hotkeyPressPrompt : status?.hotkey || vt.hotkeyNotSet}
          </button>

          <div className="flex flex-wrap items-center gap-1.5">
            {HOTKEY_PRESETS.map((preset) => {
              const active = status?.hotkey === preset;
              return (
                <button
                  key={preset}
                  type="button"
                  disabled={busy}
                  onClick={() => {
                    setRecordingHotkey(false);
                    void applyPatch({ hotkey: preset });
                  }}
                  className={`px-2.5 py-1 rounded-lg text-[11px] font-mono border transition-colors cursor-pointer ${
                    active
                      ? 'bg-accent/15 text-accent border-accent/45 font-semibold'
                      : 'bg-veron-control text-veron-muted border-veron-borderSubtle hover:text-veron-text'
                  }`}
                >
                  {preset}
                </button>
              );
            })}
          </div>
        </div>
        {status?.hotkey_error && (
          <div className="text-[11px] text-veron-warning">{status.hotkey_error}</div>
        )}
      </SettingCard>

      {/* Recognition & Microphone Settings */}
      <SettingCard
        icon={<Mic className="w-4 h-4" />}
        title={vt.optionsTitle}
      >
        <SettingRow label={vt.languageLabel} description={vt.languageDesc}>
          <div className="flex flex-wrap items-center justify-end gap-1.5">
            {packLangs.map((lang) => {
              const active = activeLangs.includes(lang);
              const isOnlyActive = active && activeLangs.length === 1;
              const meta = LANG_META[lang] ?? { code: lang.toUpperCase(), native: lang.toUpperCase() };
              return (
                <button
                  key={lang}
                  type="button"
                  disabled={busy || isOnlyActive}
                  aria-pressed={active}
                  title={meta.native}
                  onClick={() => handleToggleLang(lang)}
                  className={`inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-xl text-xs border transition-all cursor-pointer disabled:cursor-default press-scale ${
                    active
                      ? 'bg-accent/15 text-veron-text border-accent/45 shadow-sm'
                      : 'bg-veron-control/60 text-veron-faint border-veron-borderSubtle hover:text-veron-muted hover:border-veron-border'
                  }`}
                >
                  <span
                    className={`w-3.5 h-3.5 rounded-full flex items-center justify-center transition-colors ${
                      active ? 'bg-accent text-accent-fg' : 'border border-veron-borderStrong'
                    }`}
                  >
                    {active && <Check className="w-2.5 h-2.5 stroke-[3]" />}
                  </span>
                  <span className="font-mono text-[11px] font-semibold">{meta.code}</span>
                  {showNativeLangNames && (
                    <span className={`text-[11px] ${active ? 'text-veron-muted' : 'text-veron-faint'}`}>
                      {meta.native}
                    </span>
                  )}
                </button>
              );
            })}
          </div>
        </SettingRow>

        <SettingRow label={vt.deviceLabel} description={vt.deviceDesc}>
          <VoiceDropdown
            value={status?.device ?? ''}
            options={deviceOptions}
            disabled={busy}
            onChange={(dev) => void applyPatch({ device: dev })}
          />
        </SettingRow>

        <SettingRow label={vt.overlayLabel} description={vt.overlayDesc}>
          <SettingToggle
            checked={status?.overlay_enabled ?? true}
            onChange={(val) => void applyPatch({ overlay_enabled: val })}
            color="accent"
          />
        </SettingRow>
      </SettingCard>

      {/* Last Transcript Preview */}
      {status?.last_transcript && (
        <div className="rounded-xl border border-veron-borderSubtle bg-veron-card p-4 space-y-1.5">
          <div className="text-[11px] font-medium uppercase tracking-wide text-veron-faint">
            {vt.lastTranscript}
          </div>
          <div className="text-xs text-veron-text select-text break-words font-mono">
            {status.last_transcript}
          </div>
        </div>
      )}
    </div>
  );
};
