import React, { useCallback, useEffect, useRef, useState } from 'react';
import {
  AlertCircle,
  CheckCircle2,
  Cpu,
  Download,
  Eye,
  EyeOff,
  FileCode2,
  Info,
  Radio,
  RefreshCw,
  RotateCw,
  ScrollText,
  Server,
} from 'lucide-react';
import { SettingCard } from '../ui/SettingCard';
import { SettingToggle } from '../ui/SettingToggle';
import { useI18n } from '../../../i18n';
import { useServers } from '../../../hooks/useServers';
import { loadServers } from '../../../services/serverRegistry';
import {
  BridgeBinarySource,
  ReverseTunnelStateResponse,
  ServerBridgeStatus,
  fetchReverseTunnelState,
  fetchServerBridgeLogs,
  fetchServerBridgeStatus,
  installServerBridge,
  restartServerBridge,
  toggleReverseTunnelState,
} from '../../../services/api';

export interface BridgeSectionProps {
  initialServerId?: string | null;
  onOpenConfigs?: () => void;
  onToast?: (message: string) => void;
}

const DEFAULT_AGY_TIMEOUT = 600;
const MIN_AGY_TIMEOUT = 30;
const MAX_AGY_TIMEOUT = 3600;

function formatBinarySource(
  source: BridgeBinarySource,
  labels: {
    sourceBundled: string;
    sourceCached: string;
    sourceLocal: string;
    sourceGithub: string;
  }
): string {
  switch (source) {
    case 'bundled':
      return labels.sourceBundled;
    case 'cached':
      return labels.sourceCached;
    case 'local':
      return labels.sourceLocal;
    default:
      return labels.sourceGithub;
  }
}

export const BridgeSection: React.FC<BridgeSectionProps> = ({
  initialServerId,
  onOpenConfigs,
  onToast,
}) => {
  const { t, language } = useI18n();
  const bt = t.settings.bridge;
  const servers = useServers();

  const [manualServerId, setManualServerId] = useState<string | null>(null);
  const selectedServerId =
    (manualServerId && servers.some((s) => s.id === manualServerId) ? manualServerId : null) ||
    (initialServerId && servers.some((s) => s.id === initialServerId) ? initialServerId : null) ||
    servers[0]?.id ||
    '';
  const [status, setStatus] = useState<ServerBridgeStatus | null>(null);
  const [statusLoading, setStatusLoading] = useState(false);
  const [statusError, setStatusError] = useState<string | null>(null);

  // Reverse tunnel state
  const [tunnelState, setTunnelState] = useState<ReverseTunnelStateResponse | null>(null);
  const [tunnelBusy, setTunnelBusy] = useState(false);

  // Deployment form state
  const [botToken, setBotToken] = useState('');
  const [showBotToken, setShowBotToken] = useState(false);
  const [allowedUserIds, setAllowedUserIds] = useState('');
  const [ownerChatId, setOwnerChatId] = useState('');
  const [groqApiKey, setGroqApiKey] = useState('');
  const [showGroqKey, setShowGroqKey] = useState(false);
  const [agyTimeout, setAgyTimeout] = useState<string>(String(DEFAULT_AGY_TIMEOUT));
  const [botLang, setBotLang] = useState<'en' | 'ru'>(language === 'ru' ? 'ru' : 'en');
  const [telegramTopicsEnabled, setTelegramTopicsEnabled] = useState(false);
  const [pinEnv, setPinEnv] = useState(true);
  const [installInstructions, setInstallInstructions] = useState(true);
  const [forceDownload, setForceDownload] = useState(false);

  // Action state
  const [installing, setInstalling] = useState(false);
  const [restarting, setRestarting] = useState(false);
  const [actionMessage, setActionMessage] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);

  // Logs panel state
  const [logsOpen, setLogsOpen] = useState(false);
  const [logsLoading, setLogsLoading] = useState(false);
  const [logsText, setLogsText] = useState('');
  const [logsError, setLogsError] = useState<string | null>(null);

  const statusReqIdRef = useRef(0);

  // Load server registry and reverse tunnel status on mount
  useEffect(() => {
    void loadServers().catch(() => {});
    void fetchReverseTunnelState()
      .then((res) => setTunnelState(res))
      .catch(() => {});
  }, []);

  const loadBridgeStatus = useCallback(
    async (serverId: string) => {
      if (!serverId) return;
      const reqId = ++statusReqIdRef.current;
      setStatusLoading(true);
      setStatusError(null);
      try {
        const res = await fetchServerBridgeStatus(serverId);
        if (reqId !== statusReqIdRef.current) return;
        setStatus(res);
        setAllowedUserIds(res.env_summary?.allowed_user_ids || '');
        setOwnerChatId(res.env_summary?.owner_chat_id || '');
        setAgyTimeout(String(res.env_summary?.agy_timeout_seconds ?? DEFAULT_AGY_TIMEOUT));
        setBotLang(
          res.env_exists
            ? res.env_summary?.bot_lang === 'ru'
              ? 'ru'
              : 'en'
            : language === 'ru'
            ? 'ru'
            : 'en'
        );
        setTelegramTopicsEnabled(Boolean(res.env_summary?.telegram_topics_enabled));
      } catch (err: unknown) {
        if (reqId !== statusReqIdRef.current) return;
        setStatus(null);
        const msg = err instanceof Error ? err.message : bt.loadStatusError;
        setStatusError(msg || bt.loadStatusError);
      } finally {
        if (reqId === statusReqIdRef.current) {
          setStatusLoading(false);
        }
      }
    },
    [bt.loadStatusError, language]
  );

  useEffect(() => {
    if (!selectedServerId) return;
    let cancelled = false;
    const reqId = ++statusReqIdRef.current;
    void fetchServerBridgeStatus(selectedServerId)
      .then((res) => {
        if (cancelled || reqId !== statusReqIdRef.current) return;
        setStatus(res);
        setStatusError(null);
        setAllowedUserIds(res.env_summary?.allowed_user_ids || '');
        setOwnerChatId(res.env_summary?.owner_chat_id || '');
        setAgyTimeout(String(res.env_summary?.agy_timeout_seconds ?? DEFAULT_AGY_TIMEOUT));
        setBotLang(
          res.env_exists
            ? res.env_summary?.bot_lang === 'ru'
              ? 'ru'
              : 'en'
            : language === 'ru'
            ? 'ru'
            : 'en'
        );
        setTelegramTopicsEnabled(Boolean(res.env_summary?.telegram_topics_enabled));
      })
      .catch((err: unknown) => {
        if (cancelled || reqId !== statusReqIdRef.current) return;
        setStatus(null);
        const msg = err instanceof Error ? err.message : bt.loadStatusError;
        setStatusError(msg || bt.loadStatusError);
      })
      .finally(() => {
        if (!cancelled && reqId === statusReqIdRef.current) {
          setStatusLoading(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [selectedServerId, bt.loadStatusError, language]);

  const handleSelectServer = (serverId: string) => {
    setManualServerId(serverId);
    setStatus(null);
    setStatusError(null);
    setStatusLoading(true);
    setBotToken('');
    setGroqApiKey('');
    setActionMessage(null);
    setActionError(null);
    setLogsOpen(false);
    setLogsText('');
    setLogsError(null);
  };

  const handleToggleTunnel = async () => {
    if (tunnelBusy) return;
    setTunnelBusy(true);
    try {
      const updated = await toggleReverseTunnelState();
      setTunnelState(updated);
      onToast?.(updated.enabled ? bt.tunnelEnabledToast : bt.tunnelDisabledToast);
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : bt.tunnelError;
      onToast?.(msg || bt.tunnelError);
    } finally {
      setTunnelBusy(false);
    }
  };

  const handleInstall = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedServerId || installing) return;

    const trimmedTimeout = agyTimeout.trim();
    let parsedTimeout: number | undefined;
    if (trimmedTimeout !== '') {
      const n = Number(trimmedTimeout);
      if (!Number.isInteger(n) || n < MIN_AGY_TIMEOUT || n > MAX_AGY_TIMEOUT) {
        setActionError(bt.timeoutValidationError);
        return;
      }
      parsedTimeout = n;
    }

    setInstalling(true);
    setActionError(null);
    setActionMessage(null);
    try {
      const res = await installServerBridge(selectedServerId, {
        telegram_bot_token: botToken.trim() || undefined,
        allowed_user_ids: allowedUserIds.trim() || undefined,
        owner_chat_id: ownerChatId.trim() || undefined,
        groq_api_key: groqApiKey.trim() || undefined,
        agy_timeout_seconds: parsedTimeout,
        bot_lang: botLang,
        telegram_topics_enabled: telegramTopicsEnabled,
        start_service: true,
        pin_configs: pinEnv,
        install_agent_instructions: installInstructions,
        force_download: forceDownload || undefined,
      });
      setActionMessage(res.message);
      setBotToken('');
      setGroqApiKey('');
      setForceDownload(false);
      onToast?.(res.message);
      await loadBridgeStatus(selectedServerId);
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : bt.installError;
      setActionError(msg || bt.installError);
    } finally {
      setInstalling(false);
    }
  };

  const handleRestart = async () => {
    if (!selectedServerId || restarting) return;
    setRestarting(true);
    setActionError(null);
    setActionMessage(null);
    try {
      const res = await restartServerBridge(selectedServerId);
      setActionMessage(res.message);
      onToast?.(bt.restartedToast);
      await loadBridgeStatus(selectedServerId);
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : bt.restartError;
      setActionError(msg || bt.restartError);
    } finally {
      setRestarting(false);
    }
  };

  const loadLogs = useCallback(
    async (serverId: string) => {
      setLogsLoading(true);
      setLogsError(null);
      try {
        const res = await fetchServerBridgeLogs(serverId);
        setLogsText(res.logs || '');
      } catch (err: unknown) {
        const msg = err instanceof Error ? err.message : bt.logsError;
        setLogsError(msg || bt.logsError);
      } finally {
        setLogsLoading(false);
      }
    },
    [bt.logsError]
  );

  const handleToggleLogs = async () => {
    if (!selectedServerId) return;
    if (logsOpen) {
      setLogsOpen(false);
      return;
    }
    setLogsOpen(true);
    await loadLogs(selectedServerId);
  };

  const selectedServer = servers.find((s) => s.id === selectedServerId) || null;
  const serviceIsActive = status?.service_active === 'active';
  const isCheckingStatus = statusLoading || (Boolean(selectedServerId) && status === null && !statusError);

  return (
    <div className="flex flex-col gap-5 animate-fade-in">
      {/* Reverse SSH Tunnel Card */}
      <div className="rounded-2xl border border-veron-border bg-veron-card p-5 flex items-center justify-between gap-4 shadow-sm">
        <div className="flex items-start gap-3.5 min-w-0">
          <div className="w-10 h-10 rounded-xl bg-veron-control border border-veron-borderSubtle flex items-center justify-center text-veron-text shrink-0 mt-0.5">
            <Radio className={`w-5 h-5 ${tunnelState?.enabled ? 'text-veron-success' : 'text-veron-muted'}`} />
          </div>
          <div className="min-w-0">
            <div className="flex items-center gap-2 flex-wrap">
              <h3 className="text-sm font-semibold text-veron-text">{bt.tunnelTitle}</h3>
              {tunnelState && (
                <span
                  className={`text-[10px] font-mono px-2 py-0.5 rounded-md border ${
                    tunnelState.enabled
                      ? 'bg-veron-success/15 text-veron-success border-veron-success/25'
                      : 'bg-veron-control text-veron-muted border-veron-border'
                  }`}
                >
                  {tunnelState.enabled ? bt.tunnelActive : bt.tunnelInactive}
                </span>
              )}
            </div>
            <p className="text-xs text-veron-muted mt-0.5 leading-relaxed">{bt.tunnelDesc}</p>
            {tunnelState && (
              <p className="text-[11px] font-mono text-veron-faint mt-1">
                {bt.tunnelServersHint
                  .replace('{active}', String(tunnelState.active_count))
                  .replace('{configured}', String(tunnelState.configured_count))}
              </p>
            )}
          </div>
        </div>
        <SettingToggle
          checked={Boolean(tunnelState?.enabled)}
          onChange={handleToggleTunnel}
          disabled={tunnelBusy}
          color="accent"
        />
      </div>

      {/* Target VPS & Status Card */}
      {servers.length === 0 ? (
        <SettingCard
          icon={<Server className="w-4 h-4" />}
          title={bt.noServersTitle}
          description={bt.noServersDesc}
        >
          <div className="p-4 rounded-xl border border-dashed border-veron-borderSubtle bg-veron-bg/40 text-xs text-veron-muted flex items-center gap-2.5">
            <Info className="w-4 h-4 text-accent shrink-0" />
            <span>{bt.noServersDesc}</span>
          </div>
        </SettingCard>
      ) : (
        <>
          <SettingCard
            icon={<Server className="w-4 h-4" />}
            title={bt.serverCardTitle}
            description={bt.serverCardDesc}
          >
            <div className="space-y-4">
              {/* Server selector & refresh */}
              <div className="flex items-center justify-between gap-2 flex-wrap">
                <div className="flex items-center gap-1.5 flex-wrap">
                  {servers.map((srv) => {
                    const isSelected = srv.id === selectedServerId;
                    return (
                      <button
                        key={srv.id}
                        type="button"
                        onClick={() => handleSelectServer(srv.id)}
                        className={`px-3 py-1.5 rounded-xl text-xs font-medium border transition-all press-scale flex items-center gap-1.5 ${
                          isSelected
                            ? 'bg-accent/15 text-accent border-accent/40 font-semibold'
                            : 'bg-veron-bg text-veron-muted hover:text-veron-text border-veron-border hover:bg-veron-control'
                        }`}
                      >
                        <span className="truncate max-w-[180px]">{srv.name}</span>
                        <span className="text-[10px] font-mono opacity-75">
                          {srv.user}@{srv.host}
                        </span>
                      </button>
                    );
                  })}
                </div>

                <button
                  type="button"
                  onClick={() => selectedServerId && void loadBridgeStatus(selectedServerId)}
                  disabled={isCheckingStatus || !selectedServerId}
                  className="h-8 px-3 rounded-xl bg-veron-control hover:bg-veron-controlHover border border-veron-border text-xs text-veron-text flex items-center gap-1.5 transition-colors press-scale disabled:opacity-50"
                >
                  <RefreshCw className={`w-3.5 h-3.5 ${isCheckingStatus ? 'animate-spin text-accent' : ''}`} />
                  <span>{bt.refreshStatus}</span>
                </button>
              </div>

              {statusError && (
                <div className="p-3 rounded-xl bg-veron-dangerSoft border border-veron-danger/30 flex items-center gap-2 text-xs text-veron-danger">
                  <AlertCircle className="w-4 h-4 shrink-0" />
                  <span className="break-words">{statusError}</span>
                </div>
              )}

              {isCheckingStatus && !status ? (
                <div className="py-5 flex items-center justify-center gap-2 text-xs text-veron-muted">
                  <RefreshCw className="w-4 h-4 animate-spin text-accent" />
                  <span>{bt.checking}</span>
                </div>
              ) : (
                status && (
                  <div className="space-y-3">
                    <div className="grid grid-cols-2 sm:grid-cols-4 gap-2.5">
                      <div className="p-3 rounded-xl bg-veron-elevated border border-veron-border">
                        <div className="text-[11px] text-veron-muted">{bt.statusBridge}</div>
                        <div
                          className={`text-xs font-mono font-semibold mt-1 truncate ${
                            status.installed ? 'text-veron-success' : 'text-veron-muted'
                          }`}
                          title={status.version || undefined}
                        >
                          {status.installed ? status.version || bt.installed : bt.notInstalled}
                        </div>
                      </div>

                      <div className="p-3 rounded-xl bg-veron-elevated border border-veron-border">
                        <div className="text-[11px] text-veron-muted">{bt.statusMind}</div>
                        <div
                          className={`text-xs font-mono font-semibold mt-1 ${
                            status.mind_installed ? 'text-veron-success' : 'text-veron-muted'
                          }`}
                        >
                          {status.mind_installed ? bt.installed : bt.notInstalled}
                        </div>
                      </div>

                      <div className="p-3 rounded-xl bg-veron-elevated border border-veron-border">
                        <div className="text-[11px] text-veron-muted">{bt.statusService}</div>
                        <div
                          className={`text-xs font-mono font-semibold mt-1 ${
                            serviceIsActive ? 'text-veron-success' : 'text-veron-warning'
                          }`}
                        >
                          {status.service_active || 'unknown'}
                        </div>
                      </div>

                      <div className="p-3 rounded-xl bg-veron-elevated border border-veron-border">
                        <div className="text-[11px] text-veron-muted">{bt.statusSource}</div>
                        <div className="text-xs font-medium text-veron-text mt-1 truncate">
                          {formatBinarySource(status.binary_source, bt)}
                        </div>
                      </div>
                    </div>

                    {status.binary_source === 'github' && (
                      <div className="p-3 rounded-xl bg-veron-elevated border border-veron-borderSubtle flex items-start gap-2.5 text-xs text-veron-muted">
                        <Download className="w-4 h-4 text-accent shrink-0 mt-0.5" />
                        <span>{bt.githubDownloadNote.replace('{tag}', status.release_tag)}</span>
                      </div>
                    )}
                  </div>
                )
              )}
            </div>
          </SettingCard>

          {/* Configuration & Deployment Card */}
          {selectedServer && (
            <SettingCard
              icon={<Cpu className="w-4 h-4" />}
              title={bt.configCardTitle}
              description={bt.configCardDesc}
            >
              <form onSubmit={handleInstall} className="space-y-4">
                {/* Setup Hint */}
                <div className="p-3 rounded-xl bg-veron-bg/60 border border-veron-borderSubtle flex items-start gap-2.5 text-xs text-veron-muted leading-relaxed">
                  <Info className="w-4 h-4 text-accent shrink-0 mt-0.5" />
                  <div>
                    <span className="font-semibold text-veron-text">{bt.setupHintTitle}: </span>
                    <span>{bt.setupHintBody}</span>
                  </div>
                </div>

                {actionError && (
                  <div className="p-3 rounded-xl bg-veron-dangerSoft border border-veron-danger/30 flex items-center gap-2 text-xs text-veron-danger">
                    <AlertCircle className="w-4 h-4 shrink-0" />
                    <span className="break-words">{actionError}</span>
                  </div>
                )}

                {actionMessage && (
                  <div className="p-3 rounded-xl bg-veron-success/10 border border-veron-success/30 flex items-center gap-2 text-xs text-veron-success">
                    <CheckCircle2 className="w-4 h-4 shrink-0" />
                    <span>{actionMessage}</span>
                  </div>
                )}

                {/* TELEGRAM_BOT_TOKEN */}
                <div>
                  <div className="flex items-center justify-between mb-1.5">
                    <label
                      htmlFor="bridge-bot-token"
                      className="text-xs font-medium text-veron-text font-mono"
                    >
                      {bt.tokenLabel}
                    </label>
                    {status?.env_summary?.has_bot_token && (
                      <span className="text-[10px] font-mono px-2 py-0.5 rounded-md bg-veron-success/15 text-veron-success border border-veron-success/25">
                        {bt.configuredBadge}
                      </span>
                    )}
                  </div>
                  <div className="relative">
                    <input
                      id="bridge-bot-token"
                      type={showBotToken ? 'text' : 'password'}
                      value={botToken}
                      onChange={(e) => setBotToken(e.target.value)}
                      placeholder={bt.tokenPlaceholder}
                      autoComplete="off"
                      className="w-full pl-3 pr-9 py-2 bg-veron-bg border border-veron-border rounded-xl text-xs text-veron-text placeholder-veron-muted focus:outline-none focus:border-accent font-mono transition-colors"
                    />
                    <button
                      type="button"
                      onClick={() => setShowBotToken((v) => !v)}
                      aria-label="Toggle bot token visibility"
                      className="absolute right-2.5 top-1/2 -translate-y-1/2 text-veron-muted hover:text-veron-text transition-colors"
                    >
                      {showBotToken ? <EyeOff className="w-3.5 h-3.5" /> : <Eye className="w-3.5 h-3.5" />}
                    </button>
                  </div>
                </div>

                {/* ALLOWED_USER_IDS & OWNER_CHAT_ID */}
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  <div>
                    <label
                      htmlFor="bridge-allowed-ids"
                      className="block text-xs font-medium text-veron-text font-mono mb-1.5"
                    >
                      {bt.allowedIdsLabel}
                    </label>
                    <input
                      id="bridge-allowed-ids"
                      type="text"
                      value={allowedUserIds}
                      onChange={(e) => setAllowedUserIds(e.target.value)}
                      placeholder="123456789"
                      className="w-full px-3 py-2 bg-veron-bg border border-veron-border rounded-xl text-xs text-veron-text placeholder-veron-muted focus:outline-none focus:border-accent font-mono transition-colors"
                    />
                  </div>
                  <div>
                    <label
                      htmlFor="bridge-owner-chat"
                      className="block text-xs font-medium text-veron-text font-mono mb-1.5"
                    >
                      {bt.ownerChatLabel}
                    </label>
                    <input
                      id="bridge-owner-chat"
                      type="text"
                      value={ownerChatId}
                      onChange={(e) => setOwnerChatId(e.target.value)}
                      placeholder="123456789"
                      className="w-full px-3 py-2 bg-veron-bg border border-veron-border rounded-xl text-xs text-veron-text placeholder-veron-muted focus:outline-none focus:border-accent font-mono transition-colors"
                    />
                  </div>
                </div>

                {/* GROQ_API_KEY & AGY_TIMEOUT_SECONDS */}
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  <div>
                    <div className="flex items-center justify-between mb-1.5">
                      <label
                        htmlFor="bridge-groq-key"
                        className="text-xs font-medium text-veron-text font-mono"
                      >
                        {bt.groqLabel}
                      </label>
                      {status?.env_summary?.has_groq_key && (
                        <span className="text-[10px] font-mono px-2 py-0.5 rounded-md bg-veron-success/15 text-veron-success border border-veron-success/25">
                          {bt.configuredBadge}
                        </span>
                      )}
                    </div>
                    <div className="relative">
                      <input
                        id="bridge-groq-key"
                        type={showGroqKey ? 'text' : 'password'}
                        value={groqApiKey}
                        onChange={(e) => setGroqApiKey(e.target.value)}
                        placeholder={bt.groqPlaceholder}
                        autoComplete="off"
                        className="w-full pl-3 pr-9 py-2 bg-veron-bg border border-veron-border rounded-xl text-xs text-veron-text placeholder-veron-muted focus:outline-none focus:border-accent font-mono transition-colors"
                      />
                      <button
                        type="button"
                        onClick={() => setShowGroqKey((v) => !v)}
                        aria-label="Toggle Groq API key visibility"
                        className="absolute right-2.5 top-1/2 -translate-y-1/2 text-veron-muted hover:text-veron-text transition-colors"
                      >
                        {showGroqKey ? <EyeOff className="w-3.5 h-3.5" /> : <Eye className="w-3.5 h-3.5" />}
                      </button>
                    </div>
                    <p className="text-[11px] text-veron-muted mt-1">{bt.groqHint}</p>
                  </div>

                  <div>
                    <label
                      htmlFor="bridge-agy-timeout"
                      className="block text-xs font-medium text-veron-text font-mono mb-1.5"
                    >
                      {bt.timeoutLabel}
                    </label>
                    <input
                      id="bridge-agy-timeout"
                      type="number"
                      min={MIN_AGY_TIMEOUT}
                      max={MAX_AGY_TIMEOUT}
                      value={agyTimeout}
                      onChange={(e) => setAgyTimeout(e.target.value)}
                      placeholder="600"
                      className="w-full px-3 py-2 bg-veron-bg border border-veron-border rounded-xl text-xs text-veron-text placeholder-veron-muted focus:outline-none focus:border-accent font-mono transition-colors"
                    />
                    <p className="text-[11px] text-veron-muted mt-1">{bt.timeoutHint}</p>
                  </div>
                </div>

                {/* BOT_LANG & Telegram Topics */}
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 pt-1">
                  <div>
                    <div className="text-xs font-medium text-veron-text font-mono mb-1.5">
                      {bt.botLangLabel}
                    </div>
                    <div className="grid grid-cols-2 gap-1.5">
                      <button
                        type="button"
                        onClick={() => setBotLang('en')}
                        className={`h-9 px-3 rounded-xl text-xs font-medium border transition-colors press-scale ${
                          botLang === 'en'
                            ? 'bg-accent/15 text-accent border-accent/40 font-semibold'
                            : 'bg-veron-bg text-veron-muted hover:text-veron-text border-veron-border hover:bg-veron-control'
                        }`}
                      >
                        {bt.botLangEn}
                      </button>
                      <button
                        type="button"
                        onClick={() => setBotLang('ru')}
                        className={`h-9 px-3 rounded-xl text-xs font-medium border transition-colors press-scale ${
                          botLang === 'ru'
                            ? 'bg-accent/15 text-accent border-accent/40 font-semibold'
                            : 'bg-veron-bg text-veron-muted hover:text-veron-text border-veron-border hover:bg-veron-control'
                        }`}
                      >
                        {bt.botLangRu}
                      </button>
                    </div>
                    <p className="text-[11px] text-veron-muted mt-1">{bt.botLangHint}</p>
                  </div>

                  <div className="flex flex-col justify-center">
                    <label className="flex items-start gap-2 cursor-pointer text-xs text-veron-text">
                      <input
                        type="checkbox"
                        checked={telegramTopicsEnabled}
                        onChange={(e) => setTelegramTopicsEnabled(e.target.checked)}
                        className="accent-accent mt-0.5"
                      />
                      <span className="font-medium leading-snug">{bt.topicsToggleLabel}</span>
                    </label>
                    <p className="text-[11px] text-veron-muted mt-1 pl-5">{bt.topicsToggleHint}</p>
                  </div>
                </div>

                <p className="text-[11px] text-veron-muted">{bt.keepExistingHint}</p>

                {/* Options */}
                <div className="space-y-2 pt-1">
                  <label className="flex items-center gap-2 cursor-pointer text-xs text-veron-muted hover:text-veron-text transition-colors">
                    <input
                      type="checkbox"
                      checked={pinEnv}
                      onChange={(e) => setPinEnv(e.target.checked)}
                      className="accent-accent"
                    />
                    <span>{bt.pinEnvLabel}</span>
                  </label>

                  <label className="flex items-center gap-2 cursor-pointer text-xs text-veron-muted hover:text-veron-text transition-colors">
                    <input
                      type="checkbox"
                      checked={installInstructions}
                      onChange={(e) => setInstallInstructions(e.target.checked)}
                      className="accent-accent"
                    />
                    <span>{bt.installInstructionsLabel}</span>
                  </label>

                  <label className="flex items-center gap-2 cursor-pointer text-xs text-veron-muted hover:text-veron-text transition-colors">
                    <input
                      type="checkbox"
                      checked={forceDownload}
                      onChange={(e) => setForceDownload(e.target.checked)}
                      className="accent-accent"
                    />
                    <span>{bt.forceDownloadLabel}</span>
                  </label>
                </div>

                {/* Action buttons */}
                <div className="flex items-center justify-between gap-2 flex-wrap pt-3 border-t border-veron-borderSubtle">
                  <div className="flex items-center gap-2 flex-wrap">
                    <button
                      type="submit"
                      disabled={installing || statusLoading}
                      className="h-9 px-4 rounded-xl bg-accent hover:brightness-110 text-accent-fg font-semibold text-xs flex items-center gap-1.5 transition-all press-scale shadow-sm disabled:opacity-50"
                    >
                      <Cpu className={`w-3.5 h-3.5 ${installing ? 'animate-spin' : ''}`} />
                      <span>
                        {installing
                          ? bt.installing
                          : status?.installed
                          ? bt.updateBtn
                          : bt.installBtn}
                      </span>
                    </button>

                    {status?.installed && (
                      <button
                        type="button"
                        onClick={handleRestart}
                        disabled={restarting || installing}
                        className="h-9 px-3.5 rounded-xl bg-veron-control hover:bg-veron-controlHover border border-veron-border text-xs font-medium text-veron-text flex items-center gap-1.5 transition-colors press-scale disabled:opacity-50"
                      >
                        <RotateCw className={`w-3.5 h-3.5 ${restarting ? 'animate-spin text-accent' : ''}`} />
                        <span>{restarting ? bt.restarting : bt.restartBtn}</span>
                      </button>
                    )}

                    {status?.installed && (
                      <button
                        type="button"
                        onClick={handleToggleLogs}
                        disabled={logsLoading}
                        className="h-9 px-3.5 rounded-xl bg-veron-control hover:bg-veron-controlHover border border-veron-border text-xs font-medium text-veron-text flex items-center gap-1.5 transition-colors press-scale disabled:opacity-50"
                      >
                        <ScrollText className="w-3.5 h-3.5" />
                        <span>{logsOpen ? bt.logsHideBtn : bt.logsBtn}</span>
                      </button>
                    )}
                  </div>

                  {onOpenConfigs && (
                    <button
                      type="button"
                      onClick={onOpenConfigs}
                      className="h-9 px-3 rounded-xl bg-veron-bg hover:bg-veron-control border border-veron-border text-xs font-medium text-veron-muted hover:text-veron-text flex items-center gap-1.5 transition-colors press-scale"
                    >
                      <FileCode2 className="w-3.5 h-3.5" />
                      <span>{bt.openConfigsBtn}</span>
                    </button>
                  )}
                </div>

                {/* Collapsible journalctl Logs */}
                {logsOpen && (
                  <div className="rounded-xl bg-veron-bg border border-veron-border overflow-hidden">
                    <div className="px-3 py-2 border-b border-veron-borderSubtle bg-veron-cardHeader/60 flex items-center justify-between">
                      <span className="text-[11px] font-mono text-veron-muted">
                        journalctl --user -u veron-bridge.service -n 80
                      </span>
                      <button
                        type="button"
                        onClick={() => selectedServerId && void loadLogs(selectedServerId)}
                        disabled={logsLoading}
                        className="text-[11px] text-veron-muted hover:text-veron-text flex items-center gap-1 transition-colors"
                      >
                        <RefreshCw className={`w-3 h-3 ${logsLoading ? 'animate-spin text-accent' : ''}`} />
                        <span>{bt.refreshStatus}</span>
                      </button>
                    </div>
                    {logsError ? (
                      <div className="p-3 text-xs text-veron-danger">{logsError}</div>
                    ) : logsLoading ? (
                      <div className="p-4 text-xs text-veron-muted flex items-center gap-2">
                        <RefreshCw className="w-3.5 h-3.5 animate-spin text-accent" />
                        <span>{bt.logsLoading}</span>
                      </div>
                    ) : (
                      <pre className="p-3 text-[11px] font-mono text-veron-text whitespace-pre-wrap break-all max-h-72 overflow-y-auto custom-scrollbar select-text">
                        {logsText || bt.logsEmpty}
                      </pre>
                    )}
                  </div>
                )}
              </form>
            </SettingCard>
          )}
        </>
      )}
    </div>
  );
};
