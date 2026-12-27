import React, { useCallback, useEffect, useState } from 'react';
import { Check, Copy, FolderOpen, Power, RefreshCw, Save, ScrollText, ShieldCheck, X } from 'lucide-react';
import { SettingRow } from '../ui/SettingRow';
import { SettingToggle } from '../ui/SettingToggle';
import { CapturePathFormat, SystemInfo, VeronSettings } from '../../../types';
import {
  checkForUpdates,
  DiagnosticLogEntry,
  fetchReverseTunnelState,
  fetchSystemLogs,
  openLogsFolder,
  requestShutdown,
  ReverseTunnelStateResponse,
  toggleReverseTunnelState,
} from '../../../services/api';
import { useI18n } from '../../../i18n';

interface GeneralSectionProps {
  defaultCwd?: string;
  onSaveDefaultCwd?: (newCwd: string) => Promise<void>;
  capturePathFormat: CapturePathFormat;
  onSetCapturePathFormat?: (format: CapturePathFormat) => void;
  systemInfo?: SystemInfo | null;
  appSettings?: VeronSettings;
  onUpdateSettings?: (patch: Partial<VeronSettings>) => Promise<void>;
  onToast?: (msg: string) => void;
}

export const GeneralSection: React.FC<GeneralSectionProps> = ({
  defaultCwd = '',
  onSaveDefaultCwd,
  capturePathFormat,
  onSetCapturePathFormat,
  systemInfo,
  appSettings,
  onUpdateSettings,
  onToast,
}) => {
  const { t, language, setLanguage } = useI18n();
  const [cwdDraft, setCwdDraft] = useState<string | null>(null);
  const cwdInput = cwdDraft ?? defaultCwd;
  const [isSavingCwd, setIsSavingCwd] = useState(false);
  const [cwdSaved, setCwdSaved] = useState(false);
  const [isCheckingUpdate, setIsCheckingUpdate] = useState(false);
  const [updateCheckMsg, setUpdateCheckMsg] = useState<string | null>(null);
  const [confirmingQuit, setConfirmingQuit] = useState(false);
  const [tunnelState, setTunnelState] = useState<ReverseTunnelStateResponse | null>(null);
  const [tunnelBusy, setTunnelBusy] = useState(false);

  const [logsOpen, setLogsOpen] = useState(false);
  const [logsLoading, setLogsLoading] = useState(false);
  const [logLevel, setLogLevel] = useState<'all' | 'warn' | 'error'>('all');
  const [logQuery, setLogQuery] = useState('');
  const [logEntries, setLogEntries] = useState<DiagnosticLogEntry[]>([]);

  const loadDiagnosticLogs = useCallback(
    async (level: 'all' | 'warn' | 'error' = logLevel, q: string = logQuery) => {
      setLogsLoading(true);
      try {
        const res = await fetchSystemLogs({ lines: 200, level, q });
        setLogEntries(res.entries || []);
      } catch {
        onToast?.(language === 'ru' ? 'Не удалось загрузить логи' : 'Failed to load diagnostic logs');
      } finally {
        setLogsLoading(false);
      }
    },
    [logLevel, logQuery, language, onToast]
  );

  useEffect(() => {
    void fetchReverseTunnelState()
      .then((res) => setTunnelState(res))
      .catch(() => {});
  }, []);

  const handleToggleTunnel = async () => {
    if (tunnelBusy) return;
    setTunnelBusy(true);
    try {
      const updated = await toggleReverseTunnelState();
      setTunnelState(updated);
      onToast?.(
        updated.enabled ? t.settings.bridge.tunnelEnabledToast : t.settings.bridge.tunnelDisabledToast
      );
    } catch {
      onToast?.(t.settings.bridge.tunnelError);
    } finally {
      setTunnelBusy(false);
    }
  };

  const handleSaveCwd = async () => {
    const val = cwdInput.trim();
    if (!val || !onSaveDefaultCwd) return;
    setIsSavingCwd(true);
    try {
      await onSaveDefaultCwd(val);
      setCwdDraft(null);
      setCwdSaved(true);
      setTimeout(() => setCwdSaved(false), 2000);
    } finally {
      setIsSavingCwd(false);
    }
  };

  const handleCheckUpdates = async () => {
    setIsCheckingUpdate(true);
    setUpdateCheckMsg(null);
    try {
      const snap = await checkForUpdates();
      if (snap.status === 'available' && snap.latest_version) {
        setUpdateCheckMsg(`v${snap.latest_version}`);
        onToast?.(
          language === 'ru'
            ? `Найдено обновление v${snap.latest_version}`
            : `Update available: v${snap.latest_version}`
        );
      } else if (snap.status === 'up_to_date') {
        setUpdateCheckMsg(t.settings.general.upToDate);
        onToast?.(t.settings.general.upToDate);
      } else if (snap.error) {
        setUpdateCheckMsg(snap.error);
        onToast?.(snap.error);
      }
    } catch {
      onToast?.(language === 'ru' ? 'Не удалось проверить обновления' : 'Update check failed');
    } finally {
      setIsCheckingUpdate(false);
    }
  };

  const handleOpenLogs = async () => {
    try {
      await openLogsFolder();
    } catch {
      onToast?.(language === 'ru' ? 'Не удалось открыть папку логов' : 'Failed to open logs folder');
    }
  };

  const handleQuitApp = async () => {
    if (!confirmingQuit) {
      setConfirmingQuit(true);
      setTimeout(() => setConfirmingQuit(false), 4000);
      return;
    }
    setConfirmingQuit(false);
    try {
      await requestShutdown(true);
    } catch {
      onToast?.('Failed to shut down');
    }
  };

  return (
    <div className="flex flex-col gap-6 animate-fade-in">
      {/* 1. Workspace & Localization */}
      <div>
        <div className="text-xs font-semibold uppercase tracking-wider text-veron-muted mb-2 px-1">
          {language === 'ru' ? 'Рабочая среда и локализация' : 'Workspace & Localization'}
        </div>
        <div className="rounded-2xl bg-veron-card border border-veron-border px-4 sm:px-5 divide-y divide-veron-borderSubtle shadow-sm">
          <SettingRow
            label={t.settings.general.languageTitle}
            description={t.settings.general.languageDesc}
          >
            <div className="inline-flex rounded-xl p-0.5 bg-veron-elevated border border-veron-borderSubtle">
              <button
                type="button"
                onClick={() => setLanguage('en')}
                className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-medium transition-all ${
                  language === 'en'
                    ? 'bg-accent text-accent-fg font-semibold shadow-sm'
                    : 'text-veron-muted hover:text-veron-text'
                }`}
              >
                <span className="font-mono text-[10px] uppercase font-bold tracking-wider opacity-80">EN</span>
                <span>English</span>
              </button>
              <button
                type="button"
                onClick={() => setLanguage('ru')}
                className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-medium transition-all ${
                  language === 'ru'
                    ? 'bg-accent text-accent-fg font-semibold shadow-sm'
                    : 'text-veron-muted hover:text-veron-text'
                }`}
              >
                <span className="font-mono text-[10px] uppercase font-bold tracking-wider opacity-80">RU</span>
                <span>Русский</span>
              </button>
            </div>
          </SettingRow>

          <SettingRow
            label={t.settings.general.defaultCwdTitle}
            description={t.settings.general.defaultCwdDesc}
          >
            <div className="flex items-center gap-2 w-full sm:w-80">
              <input
                type="text"
                value={cwdInput}
                onChange={(e) => setCwdDraft(e.target.value)}
                placeholder={t.settings.general.defaultCwdPlaceholder}
                className="flex-1 px-3 py-1.5 rounded-xl bg-veron-elevated border border-veron-border text-veron-text text-xs focus:outline-none focus:border-accent font-mono transition-colors"
              />
              <button
                type="button"
                onClick={handleSaveCwd}
                disabled={isSavingCwd || !cwdInput.trim() || cwdInput === defaultCwd}
                className="flex items-center gap-1.5 px-3 py-1.5 rounded-xl bg-accent hover:bg-accent-hover text-accent-fg text-xs font-semibold shadow-sm transition-all disabled:opacity-40 disabled:cursor-not-allowed press-scale shrink-0"
              >
                {cwdSaved ? (
                  <>
                    <Check className="w-3.5 h-3.5 stroke-[2.5]" />
                    <span>{t.common.saved || 'Saved'}</span>
                  </>
                ) : (
                  <>
                    <Save className="w-3.5 h-3.5" />
                    <span>{t.settings.general.saveCwd}</span>
                  </>
                )}
              </button>
            </div>
          </SettingRow>
        </div>
      </div>

      {/* 2. App, Updates & Session Recovery */}
      <div>
        <div className="text-xs font-semibold uppercase tracking-wider text-veron-muted mb-2 px-1">
          {t.settings.general.updatesSectionTitle}
        </div>
        <div className="rounded-2xl bg-veron-card border border-veron-border px-4 sm:px-5 divide-y divide-veron-borderSubtle shadow-sm">
          <SettingRow
            label={t.settings.general.versionLabel}
            description={
              systemInfo?.data_dir
                ? `${t.settings.general.dataDirLabel}: ${systemInfo.data_dir}`
                : t.settings.general.versionDesc
            }
          >
            <div className="flex items-center gap-2 flex-wrap">
              <span className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-veron-elevated border border-veron-border text-xs font-mono text-veron-text">
                <ShieldCheck className="w-3.5 h-3.5 text-accent" />
                <span>v{systemInfo?.version || import.meta.env.VITE_APP_VERSION}</span>
              </span>
              <button
                type="button"
                disabled={isCheckingUpdate}
                onClick={handleCheckUpdates}
                className="flex items-center gap-1.5 px-3 py-1.5 rounded-xl bg-accent hover:bg-accent-hover text-accent-fg text-xs font-semibold transition-all disabled:opacity-50 press-scale"
              >
                <RefreshCw className={`w-3.5 h-3.5 ${isCheckingUpdate ? 'animate-spin' : ''}`} />
                <span>
                  {isCheckingUpdate
                    ? t.settings.general.checkingUpdates
                    : updateCheckMsg || t.settings.general.checkUpdatesBtn}
                </span>
              </button>
              <button
                type="button"
                onClick={() => {
                  const next = !logsOpen;
                  setLogsOpen(next);
                  if (next) void loadDiagnosticLogs(logLevel, logQuery);
                }}
                className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-xl bg-veron-elevated border border-veron-border hover:border-veron-borderHover text-veron-text text-xs font-medium transition-colors"
              >
                <ScrollText className="w-3.5 h-3.5 text-veron-muted" />
                <span>{language === 'ru' ? 'Логи' : 'Logs'}</span>
              </button>
              <button
                type="button"
                onClick={handleOpenLogs}
                className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-xl bg-veron-elevated border border-veron-border hover:border-veron-borderHover text-veron-text text-xs font-medium transition-colors"
              >
                <FolderOpen className="w-3.5 h-3.5 text-veron-muted" />
                <span>{t.settings.general.openLogsBtn}</span>
              </button>
            </div>
          </SettingRow>

          {logsOpen && (
            <div className="py-3.5 space-y-2.5">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="inline-flex rounded-lg bg-veron-elevated border border-veron-border p-0.5 text-[11px]">
                  {(['all', 'warn', 'error'] as const).map((lvl) => (
                    <button
                      key={lvl}
                      type="button"
                      onClick={() => {
                        setLogLevel(lvl);
                        void loadDiagnosticLogs(lvl, logQuery);
                      }}
                      className={`px-2 py-0.5 rounded-md uppercase font-mono transition-colors ${
                        logLevel === lvl
                          ? 'bg-accent text-accent-fg font-semibold'
                          : 'text-veron-muted hover:text-veron-text'
                      }`}
                    >
                      {lvl}
                    </button>
                  ))}
                </div>
                <div className="flex items-center gap-1.5 flex-1 max-w-xs">
                  <input
                    type="text"
                    value={logQuery}
                    onChange={(e) => setLogQuery(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') void loadDiagnosticLogs(logLevel, logQuery);
                    }}
                    placeholder={language === 'ru' ? 'Фильтр...' : 'Filter...'}
                    className="v-input flex-1 text-xs py-1 font-mono"
                  />
                  <button
                    type="button"
                    onClick={() => void loadDiagnosticLogs(logLevel, logQuery)}
                    disabled={logsLoading}
                    className="p-1.5 rounded-lg bg-veron-elevated border border-veron-border text-veron-muted hover:text-veron-text"
                    title={language === 'ru' ? 'Обновить' : 'Refresh'}
                  >
                    <RefreshCw className={`w-3.5 h-3.5 ${logsLoading ? 'animate-spin' : ''}`} />
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      const text = logEntries
                        .map((e) => `${e.ts} [${e.level}] ${e.target}: ${e.message}`)
                        .join('\n');
                      void navigator.clipboard.writeText(text).then(() => {
                        onToast?.(language === 'ru' ? 'Логи скопированы' : 'Logs copied');
                      });
                    }}
                    disabled={logEntries.length === 0}
                    className="p-1.5 rounded-lg bg-veron-elevated border border-veron-border text-veron-muted hover:text-veron-text disabled:opacity-40"
                    title={language === 'ru' ? 'Копировать' : 'Copy'}
                  >
                    <Copy className="w-3.5 h-3.5" />
                  </button>
                  <button
                    type="button"
                    onClick={() => setLogsOpen(false)}
                    className="p-1.5 rounded-lg bg-veron-elevated border border-veron-border text-veron-muted hover:text-veron-text"
                  >
                    <X className="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>

              <div className="max-h-60 overflow-y-auto custom-scrollbar rounded-xl bg-veron-bg border border-veron-border p-2.5 font-mono text-[11px] leading-relaxed space-y-1">
                {logEntries.length === 0 ? (
                  <div className="text-center text-veron-faint py-4">
                    {logsLoading
                      ? (language === 'ru' ? 'Загрузка...' : 'Loading...')
                      : (language === 'ru' ? 'Записей нет' : 'No log entries')}
                  </div>
                ) : (
                  logEntries.map((entry, idx) => (
                    <div key={`${entry.ts}-${idx}`} className="flex items-start gap-2 break-all">
                      <span className="text-veron-faint shrink-0">{entry.ts.slice(11, 19)}</span>
                      <span
                        className={`shrink-0 font-semibold ${
                          entry.level === 'ERROR'
                            ? 'text-veron-danger'
                            : entry.level === 'WARN'
                              ? 'text-veron-warning'
                              : 'text-veron-muted'
                        }`}
                      >
                        {entry.level}
                      </span>
                      <span className="text-veron-text">{entry.message}</span>
                    </div>
                  ))
                )}
              </div>
            </div>
          )}

          <SettingRow
            label={
              tunnelState?.enabled
                ? t.remoteModal.tunnelStatusEnabled
                : t.remoteModal.tunnelStatusDisabled
            }
            description={
              !tunnelState || tunnelState.configured_count === 0
                ? t.remoteModal.tunnelNoServersDesc
                : tunnelState.enabled
                  ? t.remoteModal.tunnelActiveDesc
                      .replace('{active}', String(tunnelState.active_count))
                      .replace('{configured}', String(tunnelState.configured_count))
                  : t.remoteModal.tunnelDisabledDesc
            }
          >
            <SettingToggle
              checked={Boolean(tunnelState?.enabled)}
              disabled={
                tunnelBusy ||
                (tunnelState !== null && tunnelState.configured_count === 0 && !tunnelState.enabled)
              }
              onChange={() => void handleToggleTunnel()}
              label={t.remoteModal.tunnelStatusEnabled}
            />
          </SettingRow>

          <SettingRow
            label={t.settings.general.daemonModeTitle}
            description={t.settings.general.daemonModeDesc}
          >
            <SettingToggle
              checked={appSettings?.daemon_mode_enabled ?? true}
              onChange={(checked) => onUpdateSettings?.({ daemon_mode_enabled: checked })}
              label={t.settings.general.daemonModeTitle}
            />
          </SettingRow>

          <SettingRow
            label={t.settings.general.sessionRestoreTitle}
            description={t.settings.general.sessionRestoreDesc}
          >
            <SettingToggle
              checked={appSettings?.restore_sessions_on_startup ?? true}
              onChange={(checked) => onUpdateSettings?.({ restore_sessions_on_startup: checked })}
              label={t.settings.general.sessionRestoreTitle}
            />
          </SettingRow>

          <SettingRow
            label={t.settings.general.autoCheckUpdatesTitle}
            description={t.settings.general.autoCheckUpdatesDesc}
          >
            <SettingToggle
              checked={appSettings?.auto_check_updates ?? true}
              onChange={(checked) => onUpdateSettings?.({ auto_check_updates: checked })}
              label={t.settings.general.autoCheckUpdatesTitle}
            />
          </SettingRow>

          <SettingRow
            label={t.settings.general.quitAppTitle}
            description={t.settings.general.quitAppDesc}
          >
            <button
              type="button"
              onClick={handleQuitApp}
              className={`flex items-center gap-1.5 px-3 py-1.5 rounded-xl text-xs font-semibold transition-all press-scale ${
                confirmingQuit
                  ? 'bg-red-500 text-veron-text animate-pulse'
                  : 'bg-veron-dangerSoft border border-veron-danger/25 text-veron-danger hover:bg-veron-danger/20'
              }`}
            >
              <Power className="w-3.5 h-3.5" />
              <span>
                {confirmingQuit
                  ? t.settings.general.quitAppConfirm
                  : t.settings.general.quitAppBtn}
              </span>
            </button>
          </SettingRow>
        </div>
      </div>

      {/* 3. Captures & Clipboard */}
      <div>
        <div className="text-xs font-semibold uppercase tracking-wider text-veron-muted mb-2 px-1">
          {language === 'ru' ? 'Снимки экрана и буфер' : 'Captures & Clipboard'}
        </div>
        <div className="rounded-2xl bg-veron-card border border-veron-border p-4 sm:p-5 shadow-sm">
          <div className="text-sm font-medium text-veron-text mb-1">
            {t.settings.general.captureFormatTitle}
          </div>
          <div className="text-xs text-veron-muted mb-3 leading-relaxed">
            {t.settings.general.captureFormatDesc}
          </div>
          <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
            {[
              { format: 'absolute' as CapturePathFormat, label: t.settings.general.formatAbsolute, example: 'C:/.../shot.png' },
              { format: 'relative' as CapturePathFormat, label: t.settings.general.formatRelative, example: '.veron/.../shot.png' },
              { format: 'markdown' as CapturePathFormat, label: t.settings.general.formatMarkdown, example: '![alt](path)' },
            ].map(({ format, label, example }) => {
              const isSelected = capturePathFormat === format;
              return (
                <button
                  key={format}
                  type="button"
                  onClick={() => onSetCapturePathFormat?.(format)}
                  className={`p-3 rounded-xl border text-left transition-all duration-150 press-scale ${
                    isSelected
                      ? 'bg-accent/10 border-accent text-veron-text shadow-sm'
                      : 'bg-veron-elevated border-veron-border text-veron-muted hover:border-veron-borderHover hover:text-veron-text'
                  }`}
                >
                  <div className="flex items-center justify-between mb-1">
                    <span className="text-xs font-semibold capitalize text-veron-text">{format}</span>
                    {isSelected && <Check className="w-3.5 h-3.5 text-accent" />}
                  </div>
                  <div className="text-[10px] text-veron-muted line-clamp-2 leading-relaxed">{label}</div>
                  <div className="mt-2 text-[10px] font-mono text-accent/80 truncate">{example}</div>
                </button>
              );
            })}
          </div>
        </div>
      </div>
    </div>
  );
};
