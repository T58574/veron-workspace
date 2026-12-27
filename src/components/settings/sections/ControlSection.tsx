import React, { useCallback, useEffect, useState } from 'react';
import {
  AlertCircle,
  AppWindow,
  CheckCircle2,
  Copy,
  Eye,
  Globe,
  Monitor,
  MousePointerClick,
  OctagonX,
  Plus,
  RefreshCw,
  ScrollText,
  Server,
  ShieldAlert,
  ShieldCheck,
  Trash2,
} from 'lucide-react';
import { SettingCard } from '../ui/SettingCard';
import { SettingToggle } from '../ui/SettingToggle';
import { useI18n } from '../../../i18n';
import { useServers } from '../../../hooks/useServers';
import {
  AppAliasEntry,
  ControlAuditEntry,
  ControlMode,
  ControlStatusResponse,
  RemoteControlStatusResponse,
  UpdateControlSettingsPayload,
  clearControlAudit,
  fetchControlApps,
  fetchControlAudit,
  fetchControlStatus,
  fetchServerControlStatus,
  provisionServerControl,
  saveControlApps,
  startManagedBrowser,
  stopManagedBrowser,
  triggerControlPanic,
  updateControlSettings,
} from '../../../services/api';

export interface ControlSectionProps {
  onToast?: (message: string) => void;
}

const HOTKEY_PRESETS = ['Ctrl+Shift+Pause', 'Ctrl+Alt+K', 'Ctrl+Shift+F12'];
const WIDTH_PRESETS = [1280, 1600, 1920, 2560];
const WINGET_CHROMIUM_CMD = 'winget install --id Hibbiki.Chromium -e';
const WINGET_CHROME_CMD = 'winget install --id Google.Chrome -e';

function formatAuditTime(tsMs: number): string {
  try {
    return new Date(tsMs).toLocaleTimeString([], {
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
    });
  } catch {
    return '';
  }
}

export const ControlSection: React.FC<ControlSectionProps> = ({ onToast }) => {
  const { t } = useI18n();
  const ct = t.settings.control;
  const servers = useServers();

  const [status, setStatus] = useState<ControlStatusResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [customBrowserPath, setCustomBrowserPath] = useState('');
  const [audit, setAudit] = useState<ControlAuditEntry[]>([]);
  const [browserBusy, setBrowserBusy] = useState(false);

  const [apps, setApps] = useState<AppAliasEntry[]>([]);
  const [newAlias, setNewAlias] = useState('');
  const [newTarget, setNewTarget] = useState('');
  const [appsSaving, setAppsSaving] = useState(false);

  const [selectedServerId, setSelectedServerId] = useState('');
  const [remoteStatus, setRemoteStatus] = useState<RemoteControlStatusResponse | null>(null);
  const [remoteLoading, setRemoteLoading] = useState(false);
  const [remoteError, setRemoteError] = useState<string | null>(null);
  const [provisionBusy, setProvisionBusy] = useState(false);
  const [includePc, setIncludePc] = useState(true);
  const [includeBrowser, setIncludeBrowser] = useState(true);
  const [installPlaywright, setInstallPlaywright] = useState(true);
  const [installInstructions, setInstallInstructions] = useState(true);

  const effectiveServerId =
    (selectedServerId && servers.some((s) => s.id === selectedServerId) ? selectedServerId : '') ||
    servers[0]?.id ||
    '';

  const loadAll = useCallback(async () => {
    try {
      const [s, a, appRes] = await Promise.all([
        fetchControlStatus(),
        fetchControlAudit(40),
        fetchControlApps().catch(() => ({ apps: [], path: '' })),
      ]);
      setStatus(s);
      setCustomBrowserPath(s.browser_path ?? '');
      setAudit(a.entries ?? []);
      setApps(appRes.apps ?? []);
      setError(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : ct.errorGeneric);
    } finally {
      setLoading(false);
    }
  }, [ct.errorGeneric]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const applyPatch = async (patch: UpdateControlSettingsPayload) => {
    setBusy(true);
    try {
      const next = await updateControlSettings(patch);
      setStatus(next);
      setError(null);
      onToast?.(ct.savedToast);
    } catch (err) {
      setError(err instanceof Error ? err.message : ct.errorGeneric);
    } finally {
      setBusy(false);
    }
  };

  const handlePanic = async () => {
    setBusy(true);
    try {
      const next = await triggerControlPanic();
      setStatus(next);
      const a = await fetchControlAudit(40);
      setAudit(a.entries ?? []);
      onToast?.(ct.panicToast);
    } catch (err) {
      setError(err instanceof Error ? err.message : ct.errorGeneric);
    } finally {
      setBusy(false);
    }
  };

  const handleCopy = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      onToast?.(ct.copiedToast);
    } catch {
      onToast?.(text);
    }
  };

  const handleStartBrowser = async () => {
    setBrowserBusy(true);
    try {
      const br = await startManagedBrowser();
      setStatus((prev) => (prev ? { ...prev, browser: br } : prev));
      setError(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : ct.errorGeneric);
    } finally {
      setBrowserBusy(false);
    }
  };

  const handleStopBrowser = async () => {
    setBrowserBusy(true);
    try {
      const br = await stopManagedBrowser();
      setStatus((prev) => (prev ? { ...prev, browser: br } : prev));
    } catch (err) {
      setError(err instanceof Error ? err.message : ct.errorGeneric);
    } finally {
      setBrowserBusy(false);
    }
  };

  const handleCheckRemote = useCallback(async () => {
    if (!effectiveServerId) return;
    setRemoteLoading(true);
    setRemoteError(null);
    try {
      const res = await fetchServerControlStatus(effectiveServerId);
      setRemoteStatus(res);
    } catch (err) {
      setRemoteError(err instanceof Error ? err.message : ct.errorGeneric);
    } finally {
      setRemoteLoading(false);
    }
  }, [effectiveServerId, ct.errorGeneric]);

  useEffect(() => {
    if (effectiveServerId) {
      void handleCheckRemote();
    } else {
      setRemoteStatus(null);
    }
  }, [effectiveServerId, handleCheckRemote]);

  const handleProvision = async (remove = false) => {
    if (!effectiveServerId) return;
    setProvisionBusy(true);
    setRemoteError(null);
    try {
      const res = await provisionServerControl(effectiveServerId, {
        enable_pc: includePc,
        enable_browser: includeBrowser,
        install_playwright: installPlaywright,
        install_agent_instructions: installInstructions,
        remove,
      });
      onToast?.(res.playwright_message ? `${res.message} (${res.playwright_message})` : (remove ? ct.removedToast : ct.provisionDoneToast));
      await handleCheckRemote();
      const a = await fetchControlAudit(40);
      setAudit(a.entries ?? []);
    } catch (err) {
      setRemoteError(err instanceof Error ? err.message : ct.errorGeneric);
    } finally {
      setProvisionBusy(false);
    }
  };

  const handleClearAudit = async () => {
    try {
      await clearControlAudit();
      setAudit([]);
    } catch (err) {
      setError(err instanceof Error ? err.message : ct.errorGeneric);
    }
  };

  const handleAddAppAlias = async () => {
    const alias = newAlias.trim();
    const target = newTarget.trim();
    if (!alias || !target) return;
    const next = [
      ...apps.filter((a) => a.alias.toLowerCase() !== alias.toLowerCase()),
      { alias, target, args: [] },
    ];
    setAppsSaving(true);
    try {
      await saveControlApps(next);
      setApps(next);
      setNewAlias('');
      setNewTarget('');
      onToast?.(ct.savedToast);
    } catch (err) {
      setError(err instanceof Error ? err.message : ct.errorGeneric);
    } finally {
      setAppsSaving(false);
    }
  };

  const handleDeleteAppAlias = async (alias: string) => {
    const next = apps.filter((a) => a.alias !== alias);
    setAppsSaving(true);
    try {
      await saveControlApps(next);
      setApps(next);
      onToast?.(ct.savedToast);
    } catch (err) {
      setError(err instanceof Error ? err.message : ct.errorGeneric);
    } finally {
      setAppsSaving(false);
    }
  };

  const mode: ControlMode = status?.mode ?? 'off';
  const browser = status?.browser;

  const renderBadge = (ok: boolean, label: string, warn?: boolean) => (
    <span
      className={`inline-flex items-center gap-1 px-2 py-0.5 rounded-lg text-[11px] font-medium border ${
        ok
          ? 'bg-emerald-500/10 text-emerald-400 border-emerald-500/30'
          : warn
            ? 'bg-amber-500/10 text-amber-400 border-amber-500/30'
            : 'bg-veron-control text-veron-muted border-veron-borderSubtle'
      }`}
    >
      {ok ? <CheckCircle2 className="w-3 h-3" /> : <AlertCircle className="w-3 h-3" />}
      {label}
    </span>
  );

  return (
    <div className="flex flex-col gap-5 animate-fade-in">
      {!loading && status && !status.platform_supported && (
        <div className="rounded-xl border border-amber-500/30 bg-amber-500/10 px-4 py-3 text-xs text-amber-300 flex items-center gap-2.5">
          <ShieldAlert className="w-4 h-4 shrink-0" />
          <span>{ct.unsupportedBanner}</span>
        </div>
      )}

      {error && (
        <div className="rounded-xl border border-red-500/30 bg-red-500/10 px-4 py-3 text-xs text-red-300 flex items-center justify-between gap-3">
          <span className="break-words">{error}</span>
          <button
            type="button"
            onClick={() => void loadAll()}
            className="v-btn text-xs px-2.5 py-1 shrink-0"
          >
            {ct.auditRefreshBtn}
          </button>
        </div>
      )}

      {/* Master Mode + Emergency Stop */}
      <SettingCard
        icon={<ShieldCheck className="w-4 h-4" />}
        title={ct.modeCardTitle}
        description={ct.modeCardDesc}
        badge={
          status?.is_active_recently
            ? renderBadge(true, ct.activeNow)
            : undefined
        }
      >
        <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
          <div className="inline-flex rounded-xl bg-veron-control p-1 border border-veron-borderSubtle">
            {(['off', 'observe', 'full'] as ControlMode[]).map((m) => {
              const active = mode === m;
              const label =
                m === 'off' ? ct.modeOff : m === 'observe' ? ct.modeObserve : ct.modeFull;
              return (
                <button
                  key={m}
                  type="button"
                  disabled={busy}
                  onClick={() => void applyPatch({ mode: m })}
                  className={`px-3 py-1.5 rounded-lg text-xs font-medium transition-colors press-scale ${
                    active
                      ? 'bg-accent text-white shadow-sm'
                      : 'text-veron-muted hover:text-veron-text'
                  }`}
                >
                  {label}
                </button>
              );
            })}
          </div>

          <button
            type="button"
            disabled={busy}
            onClick={() => void handlePanic()}
            className="v-btn-danger inline-flex items-center justify-center gap-1.5 px-3.5 py-1.5 text-xs font-medium press-scale"
          >
            <OctagonX className="w-3.5 h-3.5" />
            {ct.panicBtn}
          </button>
        </div>
      </SettingCard>

      {/* Capabilities */}
      <div className="rounded-2xl border border-veron-border bg-veron-card divide-y divide-veron-borderSubtle overflow-hidden shadow-sm">
        <div className="p-4 sm:p-5 flex items-center justify-between gap-4">
          <div className="flex items-start gap-3 min-w-0">
            <Monitor className="w-4 h-4 text-veron-muted mt-0.5 shrink-0" />
            <div className="min-w-0">
              <div className="text-sm font-medium text-veron-text">{ct.screenTitle}</div>
              <div className="text-xs text-veron-muted mt-0.5">{ct.screenDesc}</div>
            </div>
          </div>
          <SettingToggle
            checked={status?.screen_enabled ?? false}
            onChange={(val) => void applyPatch({ screen_enabled: val })}
            color="accent"
          />
        </div>

        <div className="p-4 sm:p-5 flex items-center justify-between gap-4">
          <div className="flex items-start gap-3 min-w-0">
            <MousePointerClick className="w-4 h-4 text-veron-muted mt-0.5 shrink-0" />
            <div className="min-w-0">
              <div className="text-sm font-medium text-veron-text">{ct.inputTitle}</div>
              <div className="text-xs text-veron-muted mt-0.5">{ct.inputDesc}</div>
            </div>
          </div>
          <SettingToggle
            checked={status?.input_enabled ?? false}
            onChange={(val) => void applyPatch({ input_enabled: val })}
            color="accent"
          />
        </div>

        <div className="p-4 sm:p-5 flex items-center justify-between gap-4">
          <div className="flex items-start gap-3 min-w-0">
            <Globe className="w-4 h-4 text-veron-muted mt-0.5 shrink-0" />
            <div className="min-w-0">
              <div className="text-sm font-medium text-veron-text">{ct.browserCapTitle}</div>
              <div className="text-xs text-veron-muted mt-0.5">{ct.browserCapDesc}</div>
            </div>
          </div>
          <SettingToggle
            checked={status?.browser_enabled ?? false}
            onChange={(val) => void applyPatch({ browser_enabled: val })}
            color="accent"
          />
        </div>

        <div className="p-4 sm:p-5 flex items-center justify-between gap-4">
          <div className="flex items-start gap-3 min-w-0">
            <Eye className="w-4 h-4 text-veron-muted mt-0.5 shrink-0" />
            <div className="min-w-0">
              <div className="text-sm font-medium text-veron-text">On-screen activity indicator</div>
              <div className="text-xs text-veron-muted mt-0.5">
                Show a click-through indicator pill on screen while the agent controls PC (hidden from screenshots)
              </div>
            </div>
          </div>
          <SettingToggle
            checked={status?.overlay_enabled ?? true}
            onChange={(val) => void applyPatch({ overlay_enabled: val })}
            color="accent"
          />
        </div>

        <div className="px-4 sm:px-5 py-3 bg-veron-elevated text-[11px] text-veron-muted leading-relaxed">
          {ct.execCaveat}
        </div>
      </div>

      {/* Kill-Switch & Capture Tuning */}
      <SettingCard
        icon={<ShieldAlert className="w-4 h-4" />}
        title={ct.safetyTitle}
        description={ct.safetyDesc}
        badge={
          status?.kill_hotkey_registered
            ? renderBadge(true, ct.hotkeyRegistered)
            : renderBadge(false, ct.hotkeyError, Boolean(status?.kill_hotkey_error))
        }
      >
        <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
          <div>
            <label className="block text-[11px] font-medium text-veron-muted mb-1">
              {ct.hotkeyLabel}
            </label>
            <select
              value={status?.kill_hotkey ?? 'Ctrl+Shift+Pause'}
              onChange={(e) => void applyPatch({ kill_hotkey: e.target.value })}
              className="v-input w-full text-xs"
            >
              {HOTKEY_PRESETS.map((hk) => (
                <option key={hk} value={hk}>
                  {hk}
                </option>
              ))}
            </select>
          </div>
          <div>
            <label className="block text-[11px] font-medium text-veron-muted mb-1">
              {ct.maxWidthLabel}
            </label>
            <select
              value={status?.screenshot_max_width ?? 1600}
              onChange={(e) =>
                void applyPatch({ screenshot_max_width: Number(e.target.value) })
              }
              className="v-input w-full text-xs"
            >
              {WIDTH_PRESETS.map((w) => (
                <option key={w} value={w}>
                  {w} px
                </option>
              ))}
            </select>
          </div>
          <div>
            <label className="block text-[11px] font-medium text-veron-muted mb-1">
              {ct.qualityLabel}: {status?.screenshot_quality ?? 80}
            </label>
            <input
              type="range"
              min={40}
              max={95}
              step={5}
              value={status?.screenshot_quality ?? 80}
              onChange={(e) =>
                void applyPatch({ screenshot_quality: Number(e.target.value) })
              }
              className="w-full mt-2 accent-current cursor-pointer"
            />
          </div>
        </div>
      </SettingCard>

      {/* Managed Browser (Playwright CDP) */}
      <SettingCard
        icon={<Globe className="w-4 h-4" />}
        title={ct.browserCardTitle}
        description={ct.browserCardDesc}
        badge={renderBadge(Boolean(browser?.running), browser?.running ? ct.browserRunning : ct.browserStopped)}
      >
        <div className="space-y-3.5">
          {browser && browser.discovery.detected.length === 0 && (
            <div className="rounded-xl border border-amber-500/30 bg-amber-500/10 p-3.5 space-y-2 text-xs text-veron-text">
              <div className="font-semibold text-amber-300">
                {browser.discovery.firefox_found ? ct.firefoxOnlyTitle : ct.browserNoneFound}
              </div>
              {browser.discovery.firefox_found && (
                <p className="text-veron-muted leading-relaxed">{ct.firefoxOnlyDesc}</p>
              )}
              <p className="text-veron-muted">{ct.browserInstallHint}</p>
              <div className="flex flex-col gap-1.5">
                {[WINGET_CHROMIUM_CMD, WINGET_CHROME_CMD].map((cmd) => (
                  <div
                    key={cmd}
                    className="flex items-center justify-between gap-2 rounded-lg bg-veron-bg border border-veron-borderSubtle px-2.5 py-1.5 font-mono text-[11px]"
                  >
                    <span className="truncate">{cmd}</span>
                    <button
                      type="button"
                      onClick={() => void handleCopy(cmd)}
                      className="inline-flex items-center gap-1 text-veron-muted hover:text-veron-text shrink-0"
                    >
                      <Copy className="w-3 h-3" />
                      {ct.copyCmdBtn}
                    </button>
                  </div>
                ))}
              </div>
            </div>
          )}

          {browser && browser.discovery.detected.length > 0 && (
            <div className="text-xs">
              <div className="text-[11px] font-medium text-veron-muted mb-1">
                {ct.browserDetectedLabel}
              </div>
              <div className="space-y-1">
                {browser.discovery.detected.map((b) => (
                  <div
                    key={b.path}
                    className="flex items-center justify-between gap-2 rounded-lg bg-veron-elevated border border-veron-borderSubtle px-3 py-1.5"
                  >
                    <span className="font-medium text-veron-text shrink-0">{b.name}</span>
                    <span className="font-mono text-[11px] text-veron-muted truncate">{b.path}</span>
                  </div>
                ))}
              </div>
            </div>
          )}

          <div className="flex flex-col sm:flex-row gap-2">
            <div className="flex-1">
              <label className="block text-[11px] font-medium text-veron-muted mb-1">
                {ct.customPathLabel}
              </label>
              <input
                type="text"
                value={customBrowserPath}
                onChange={(e) => setCustomBrowserPath(e.target.value)}
                placeholder={ct.customPathPlaceholder}
                className="v-input w-full text-xs font-mono"
              />
            </div>
            <div className="flex items-end gap-2">
              <button
                type="button"
                disabled={busy}
                onClick={() => void applyPatch({ browser_path: customBrowserPath })}
                className="v-btn px-3 py-1.5 text-xs"
              >
                {ct.savePathBtn}
              </button>
              <button
                type="button"
                onClick={() => void loadAll()}
                className="v-btn px-2.5 py-1.5 text-xs"
                title={ct.auditRefreshBtn}
              >
                <RefreshCw className="w-3.5 h-3.5" />
              </button>
            </div>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
            <div className="text-[11px] text-veron-muted font-mono truncate">
              {ct.profilePathLabel}: {browser?.profile_dir ?? '-'}
            </div>
            <div className="flex items-center gap-2 shrink-0">
              {browser?.running ? (
                <button
                  type="button"
                  disabled={browserBusy}
                  onClick={() => void handleStopBrowser()}
                  className="v-btn-danger px-3 py-1.5 text-xs"
                >
                  {ct.stopBrowserBtn}
                </button>
              ) : (
                <button
                  type="button"
                  disabled={browserBusy || !status?.can_browser}
                  onClick={() => void handleStartBrowser()}
                  className="v-btn-accent px-3 py-1.5 text-xs disabled:opacity-50"
                >
                  {ct.startBrowserBtn}
                </button>
              )}
            </div>
          </div>
        </div>
      </SettingCard>

      {/* Remote SSH Auto-Provisioning */}
      <SettingCard
        icon={<Server className="w-4 h-4" />}
        title={ct.provisionCardTitle}
        description={ct.provisionCardDesc}
      >
        {servers.length === 0 ? (
          <div className="text-xs text-veron-muted">{ct.noServersHint}</div>
        ) : (
          <div className="space-y-3.5">
            <div className="flex flex-col sm:flex-row gap-2">
              <select
                value={effectiveServerId}
                onChange={(e) => setSelectedServerId(e.target.value)}
                className="v-input flex-1 text-xs"
              >
                {servers.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.name} ({s.user}@{s.host})
                  </option>
                ))}
              </select>
              <button
                type="button"
                disabled={remoteLoading}
                onClick={() => void handleCheckRemote()}
                className="v-btn inline-flex items-center justify-center gap-1.5 px-3 py-1.5 text-xs shrink-0"
              >
                <RefreshCw className={`w-3.5 h-3.5 ${remoteLoading ? 'animate-spin' : ''}`} />
                {remoteLoading ? ct.checkingRemote : ct.checkRemoteBtn}
              </button>
            </div>

            {remoteError && (
              <div className="rounded-xl border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-300">
                {remoteError}
              </div>
            )}

            {remoteStatus && (
              <div className="grid grid-cols-2 sm:grid-cols-3 gap-2 text-xs">
                <div className="rounded-xl bg-veron-elevated border border-veron-borderSubtle p-2.5 flex items-center justify-between gap-2">
                  <span className="text-veron-muted">{ct.remoteBridge}</span>
                  {renderBadge(
                    remoteStatus.bridge_installed,
                    remoteStatus.bridge_installed ? ct.statusOk : ct.statusMissing
                  )}
                </div>
                <div className="rounded-xl bg-veron-elevated border border-veron-borderSubtle p-2.5 flex items-center justify-between gap-2">
                  <span className="text-veron-muted">{ct.remoteBridgeMcp}</span>
                  {renderBadge(
                    remoteStatus.bridge_supports_mcp,
                    remoteStatus.bridge_supports_mcp ? ct.statusOk : ct.statusOld,
                    remoteStatus.bridge_installed && !remoteStatus.bridge_supports_mcp
                  )}
                </div>
                <div className="rounded-xl bg-veron-elevated border border-veron-borderSubtle p-2.5 flex items-center justify-between gap-2">
                  <span className="text-veron-muted">{ct.remoteNode}</span>
                  {renderBadge(
                    remoteStatus.node_available && remoteStatus.npm_available,
                    remoteStatus.node_available && remoteStatus.npm_available ? ct.statusOk : ct.statusMissing
                  )}
                </div>
                <div className="rounded-xl bg-veron-elevated border border-veron-borderSubtle p-2.5 flex items-center justify-between gap-2">
                  <span className="text-veron-muted">{ct.remotePlaywright}</span>
                  {renderBadge(
                    remoteStatus.playwright_installed,
                    remoteStatus.playwright_installed ? remoteStatus.playwright_version : ct.statusMissing
                  )}
                </div>
                <div className="rounded-xl bg-veron-elevated border border-veron-borderSubtle p-2.5 flex items-center justify-between gap-2">
                  <span className="text-veron-muted">{ct.remoteMcpPc}</span>
                  {renderBadge(
                    remoteStatus.veron_pc_configured,
                    remoteStatus.veron_pc_configured ? ct.statusOk : ct.statusMissing
                  )}
                </div>
                <div className="rounded-xl bg-veron-elevated border border-veron-borderSubtle p-2.5 flex items-center justify-between gap-2">
                  <span className="text-veron-muted">{ct.remoteMcpBrowser}</span>
                  {renderBadge(
                    remoteStatus.veron_browser_configured,
                    remoteStatus.veron_browser_configured ? ct.statusOk : ct.statusMissing
                  )}
                </div>
                <div className="rounded-xl bg-veron-elevated border border-veron-borderSubtle p-2.5 flex items-center justify-between gap-2">
                  <span className="text-veron-muted">{ct.remoteGeminiMd}</span>
                  {renderBadge(
                    Boolean(remoteStatus.gemini_md_configured),
                    remoteStatus.gemini_md_configured ? ct.statusOk : ct.statusMissing
                  )}
                </div>
              </div>
            )}

            <div className="space-y-2 text-xs text-veron-text">
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={includePc}
                  onChange={(e) => setIncludePc(e.target.checked)}
                />
                <span>{ct.optIncludePc}</span>
              </label>
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={includeBrowser}
                  onChange={(e) => setIncludeBrowser(e.target.checked)}
                />
                <span>{ct.optIncludeBrowser}</span>
              </label>
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={installPlaywright}
                  onChange={(e) => setInstallPlaywright(e.target.checked)}
                  disabled={!includeBrowser}
                />
                <span className={!includeBrowser ? 'text-veron-faint' : ''}>
                  {ct.optInstallPlaywright}
                </span>
              </label>
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={installInstructions}
                  onChange={(e) => setInstallInstructions(e.target.checked)}
                />
                <span>{ct.optInstallInstructions}</span>
              </label>
            </div>

            <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
              <div className="text-[11px] text-veron-muted max-w-md leading-relaxed">
                {ct.provisionNote}
              </div>
              <div className="flex items-center gap-2 shrink-0">
                <button
                  type="button"
                  disabled={provisionBusy}
                  onClick={() => void handleProvision(true)}
                  className="v-btn-danger-ghost px-3 py-1.5 text-xs"
                >
                  {ct.removeMcpBtn}
                </button>
                <button
                  type="button"
                  disabled={provisionBusy || (!includePc && !includeBrowser)}
                  onClick={() => void handleProvision(false)}
                  className="v-btn-accent px-3.5 py-1.5 text-xs font-medium disabled:opacity-50"
                >
                  {provisionBusy ? ct.provisioning : ct.provisionBtn}
                </button>
              </div>
            </div>
          </div>
        )}
      </SettingCard>

      {/* App Launch Aliases (apps.json) */}
      <SettingCard
        icon={<AppWindow className="w-4 h-4" />}
        title="App Launch Aliases (apps.json)"
        description="Short names for instant native launch via pc_launch without PowerShell."
      >
        <div className="space-y-3">
          {apps.length > 0 && (
            <div className="divide-y divide-veron-borderSubtle rounded-xl border border-veron-borderSubtle bg-veron-elevated overflow-hidden">
              {apps.map((item) => (
                <div
                  key={item.alias}
                  className="px-3 py-2 flex items-center justify-between gap-3 text-xs"
                >
                  <div className="flex items-center gap-2 min-w-0">
                    <span className="font-mono font-semibold text-accent shrink-0">
                      {item.alias}
                    </span>
                    <span className="font-mono text-veron-muted truncate">{item.target}</span>
                  </div>
                  <button
                    type="button"
                    disabled={appsSaving}
                    onClick={() => void handleDeleteAppAlias(item.alias)}
                    className="p-1 rounded text-veron-faint hover:text-veron-danger transition-colors shrink-0"
                    title="Delete alias"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                </div>
              ))}
            </div>
          )}

          <div className="grid grid-cols-1 sm:grid-cols-[140px_1fr_auto] gap-2">
            <input
              type="text"
              value={newAlias}
              onChange={(e) => setNewAlias(e.target.value)}
              placeholder="obs"
              className="v-input text-xs font-mono"
            />
            <input
              type="text"
              value={newTarget}
              onChange={(e) => setNewTarget(e.target.value)}
              placeholder="C:\Program Files\obs-studio\bin\64bit\obs64.exe"
              className="v-input text-xs font-mono"
            />
            <button
              type="button"
              disabled={appsSaving || !newAlias.trim() || !newTarget.trim()}
              onClick={() => void handleAddAppAlias()}
              className="v-btn-accent inline-flex items-center justify-center gap-1 px-3 py-1.5 text-xs font-medium disabled:opacity-50"
            >
              <Plus className="w-3.5 h-3.5" />
              Add
            </button>
          </div>
        </div>
      </SettingCard>

      {/* Audit Log */}
      <SettingCard
        icon={<ScrollText className="w-4 h-4" />}
        title={ct.auditTitle}
        description={ct.auditDesc}
      >
        <div className="flex items-center justify-end gap-2 mb-2.5">
          <button
            type="button"
            onClick={() => void loadAll()}
            className="v-btn inline-flex items-center gap-1 px-2.5 py-1 text-xs"
          >
            <RefreshCw className="w-3 h-3" />
            {ct.auditRefreshBtn}
          </button>
          <button
            type="button"
            disabled={audit.length === 0}
            onClick={() => void handleClearAudit()}
            className="v-btn inline-flex items-center gap-1 px-2.5 py-1 text-xs disabled:opacity-40"
          >
            <Trash2 className="w-3 h-3" />
            {ct.auditClearBtn}
          </button>
        </div>

        {audit.length === 0 ? (
          <div className="text-xs text-veron-muted py-4 text-center">{ct.auditEmpty}</div>
        ) : (
          <div className="max-h-56 overflow-y-auto custom-scrollbar divide-y divide-veron-borderSubtle rounded-xl border border-veron-borderSubtle bg-veron-elevated">
            {audit.map((entry, idx) => (
              <div
                key={`${entry.ts_ms}-${idx}`}
                className="px-3 py-2 flex items-center justify-between gap-3 text-xs font-mono"
              >
                <div className="flex items-center gap-2 min-w-0">
                  <span className="text-veron-faint shrink-0">{formatAuditTime(entry.ts_ms)}</span>
                  <span className="text-veron-text font-semibold shrink-0">{entry.action}</span>
                  <span className="text-veron-muted truncate">{entry.detail}</span>
                </div>
                <span
                  className={`shrink-0 text-[10px] font-semibold px-1.5 py-0.5 rounded ${
                    entry.allowed
                      ? 'bg-emerald-500/10 text-emerald-400'
                      : 'bg-red-500/10 text-red-400'
                  }`}
                >
                  {entry.allowed ? ct.auditAllowed : ct.auditBlocked}
                </span>
              </div>
            ))}
          </div>
        )}
      </SettingCard>
    </div>
  );
};
