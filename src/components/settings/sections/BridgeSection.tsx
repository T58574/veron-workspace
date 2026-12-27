import React, { useCallback, useEffect, useRef, useState } from 'react';
import {
  AlertCircle,
  CheckCircle2,
  ChevronDown,
  Download,
  Eye,
  EyeOff,
  FileCode2,
  RefreshCw,
  RotateCw,
  ScrollText,
  Server,
} from 'lucide-react';
import { useI18n } from '../../../i18n';
import { useServers } from '../../../hooks/useServers';
import { loadServers } from '../../../services/serverRegistry';
import {
  ServerBridgeStatus,
  fetchServerBridgeLogs,
  fetchServerBridgeStatus,
  installServerBridge,
  restartServerBridge,
} from '../../../services/api';

export interface BridgeSectionProps {
  initialServerId?: string | null;
  onOpenConfigs?: () => void;
  onToast?: (message: string) => void;
}

const DEFAULT_AGY_TIMEOUT = 600;

export const BridgeSection: React.FC<BridgeSectionProps> = ({
  initialServerId,
  onOpenConfigs,
  onToast,
}) => {
  const { t, language } = useI18n();
  const bt = t.settings.bridge;
  const isRu = language === 'ru';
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

  // Minimal 2-field setup form
  const [botToken, setBotToken] = useState('');
  const [showBotToken, setShowBotToken] = useState(false);
  const [telegramUserId, setTelegramUserId] = useState('');
  const [botLang, setBotLang] = useState<'en' | 'ru'>(isRu ? 'ru' : 'en');

  // Optional advanced drawer (collapsed by default)
  const [showAdvanced, setShowAdvanced] = useState(false);
  const [agyTimeout, setAgyTimeout] = useState<string>(String(DEFAULT_AGY_TIMEOUT));
  const [forceDownload, setForceDownload] = useState(false);

  // Action states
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

  useEffect(() => {
    void loadServers().catch(() => {});
  }, []);

  const applyStatusToForm = useCallback(
    (res: ServerBridgeStatus) => {
      setStatus(res);
      setTelegramUserId(
        res.env_summary?.allowed_user_ids || res.env_summary?.owner_chat_id || ''
      );
      setAgyTimeout(String(res.env_summary?.agy_timeout_seconds ?? DEFAULT_AGY_TIMEOUT));
      setBotLang(
        res.env_exists
          ? res.env_summary?.bot_lang === 'ru'
            ? 'ru'
            : 'en'
          : isRu
            ? 'ru'
            : 'en'
      );
    },
    [isRu]
  );

  const loadBridgeStatus = useCallback(
    async (serverId: string) => {
      if (!serverId) return;
      const reqId = ++statusReqIdRef.current;
      setStatusLoading(true);
      setStatusError(null);
      try {
        const res = await fetchServerBridgeStatus(serverId);
        if (reqId !== statusReqIdRef.current) return;
        applyStatusToForm(res);
      } catch (err: unknown) {
        if (reqId !== statusReqIdRef.current) return;
        setStatus(null);
        setStatusError(err instanceof Error ? err.message : bt.loadStatusError);
      } finally {
        if (reqId === statusReqIdRef.current) setStatusLoading(false);
      }
    },
    [applyStatusToForm, bt.loadStatusError]
  );

  useEffect(() => {
    if (!selectedServerId) return;
    void loadBridgeStatus(selectedServerId);
  }, [selectedServerId, loadBridgeStatus]);

  const handleSelectServer = (serverId: string) => {
    setManualServerId(serverId);
    setBotToken('');
    setActionMessage(null);
    setActionError(null);
    setLogsOpen(false);
    setLogsText('');
    setLogsError(null);
  };

  const handleInstall = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedServerId || installing) return;

    const cleanIds = telegramUserId.trim();
    const firstOwner = cleanIds.split(',')[0]?.trim() || '';
    const parsedTimeout = Number(agyTimeout.trim());

    setInstalling(true);
    setActionError(null);
    setActionMessage(null);
    try {
      const res = await installServerBridge(selectedServerId, {
        telegram_bot_token: botToken.trim() || undefined,
        allowed_user_ids: cleanIds || undefined,
        owner_chat_id: firstOwner || undefined,
        agy_timeout_seconds:
          Number.isInteger(parsedTimeout) && parsedTimeout >= 30 && parsedTimeout <= 3600
            ? parsedTimeout
            : DEFAULT_AGY_TIMEOUT,
        bot_lang: botLang,
        telegram_topics_enabled: false,
        start_service: true,
        pin_configs: true,
        install_agent_instructions: true,
        force_download: forceDownload || undefined,
      });
      setBotToken('');
      setForceDownload(false);
      const msg = res.message || bt.restartedToast;
      setActionMessage(msg);
      onToast?.(msg);
      await loadBridgeStatus(selectedServerId);
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : bt.installError;
      setActionError(msg);
      onToast?.(msg);
    } finally {
      setInstalling(false);
    }
  };

  const handleRestart = async () => {
    if (!selectedServerId || restarting) return;
    setRestarting(true);
    setActionError(null);
    try {
      await restartServerBridge(selectedServerId);
      onToast?.(bt.restartedToast);
      await loadBridgeStatus(selectedServerId);
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : bt.restartError;
      setActionError(msg);
      onToast?.(msg);
    } finally {
      setRestarting(false);
    }
  };

  const handleLoadLogs = async () => {
    if (!selectedServerId) return;
    setLogsOpen(true);
    setLogsLoading(true);
    setLogsError(null);
    try {
      const res = await fetchServerBridgeLogs(selectedServerId);
      setLogsText(res.logs || '');
    } catch (err: unknown) {
      setLogsError(err instanceof Error ? err.message : bt.logsError);
    } finally {
      setLogsLoading(false);
    }
  };

  const isRunning = status?.service_active === 'active';
  const isInstalled = Boolean(status?.installed);

  if (servers.length === 0) {
    return (
      <div className="rounded-2xl bg-veron-card border border-veron-border p-6 text-center space-y-2">
        <Server className="w-6 h-6 text-veron-faint mx-auto" />
        <div className="text-sm font-medium text-veron-text">{bt.noServersTitle}</div>
        <div className="text-xs text-veron-muted">{bt.noServersDesc}</div>
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-4 animate-fade-in">
      {/* 1. Compact Status & Controls Bar */}
      <div className="rounded-2xl bg-veron-card border border-veron-border p-4 flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3 min-w-0">
          <span
            className={`w-2.5 h-2.5 rounded-full shrink-0 ${
              isRunning
                ? 'bg-veron-success shadow-[0_0_8px_var(--veron-success)]'
                : isInstalled
                  ? 'bg-veron-warning'
                  : 'bg-veron-faint'
            }`}
          />
          <div className="min-w-0">
            <div className="flex items-center gap-2 flex-wrap">
              <select
                value={selectedServerId}
                onChange={(e) => handleSelectServer(e.target.value)}
                className="bg-veron-elevated border border-veron-border rounded-lg px-2.5 py-1 text-xs font-semibold text-veron-text focus:outline-none focus:border-accent"
              >
                {servers.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.name} ({s.user}@{s.host})
                  </option>
                ))}
              </select>
              <span className="text-xs text-veron-muted">
                {statusLoading
                  ? '...'
                  : isRunning
                    ? isRu
                      ? 'Активен'
                      : 'Running'
                    : isInstalled
                      ? isRu
                        ? 'Остановлен'
                        : 'Stopped'
                      : isRu
                        ? 'Не установлен'
                        : 'Not installed'}
              </span>
              {status?.version && (
                <span className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-veron-elevated text-veron-faint border border-veron-borderSubtle">
                  {status.version}
                </span>
              )}
            </div>
          </div>
        </div>

        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => void loadBridgeStatus(selectedServerId)}
            disabled={statusLoading}
            title={isRu ? 'Обновить статус' : 'Refresh status'}
            className="p-2 rounded-xl bg-veron-elevated border border-veron-border text-veron-muted hover:text-veron-text transition-colors press-scale cursor-pointer"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${statusLoading ? 'animate-spin' : ''}`} />
          </button>
          {isInstalled && (
            <>
              <button
                type="button"
                onClick={handleRestart}
                disabled={restarting}
                className="px-2.5 py-1.5 rounded-xl bg-veron-elevated border border-veron-border text-xs font-medium text-veron-text hover:border-veron-borderHover flex items-center gap-1.5 transition-colors press-scale cursor-pointer"
              >
                <RotateCw className={`w-3.5 h-3.5 ${restarting ? 'animate-spin' : ''}`} />
                <span>{bt.restartBtn}</span>
              </button>
              <button
                type="button"
                onClick={handleLoadLogs}
                className="px-2.5 py-1.5 rounded-xl bg-veron-elevated border border-veron-border text-xs font-medium text-veron-text hover:border-veron-borderHover flex items-center gap-1.5 transition-colors press-scale cursor-pointer"
              >
                <ScrollText className="w-3.5 h-3.5" />
                <span>{bt.logsBtn}</span>
              </button>
            </>
          )}
          {onOpenConfigs && isInstalled && (
            <button
              type="button"
              onClick={onOpenConfigs}
              title={bt.openConfigsBtn}
              className="p-2 rounded-xl bg-veron-elevated border border-veron-border text-veron-muted hover:text-veron-text transition-colors press-scale cursor-pointer"
            >
              <FileCode2 className="w-3.5 h-3.5" />
            </button>
          )}
        </div>
      </div>

      {statusError && (
        <div className="rounded-xl bg-veron-dangerSoft border border-veron-danger/30 px-3.5 py-2.5 text-xs text-veron-danger flex items-center gap-2">
          <AlertCircle className="w-4 h-4 shrink-0" />
          <span className="break-words">{statusError}</span>
        </div>
      )}

      {/* 2. Clean 2-Field Setup Form */}
      <form
        onSubmit={handleInstall}
        className="rounded-2xl bg-veron-card border border-veron-border p-5 space-y-4"
      >
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
          {/* Bot Token */}
          <div className="space-y-1.5">
            <div className="flex items-center justify-between">
              <label htmlFor="bridge-bot-token" className="text-xs font-medium text-veron-text">
                Telegram Bot Token
              </label>
              {status?.env_summary?.has_bot_token && (
                <span className="text-[10px] font-medium text-veron-success">
                  {isRu ? 'Сохранён' : 'Saved'}
                </span>
              )}
            </div>
            <div className="relative">
              <input
                id="bridge-bot-token"
                type={showBotToken ? 'text' : 'password'}
                value={botToken}
                onChange={(e) => setBotToken(e.target.value)}
                placeholder={
                  status?.env_summary?.has_bot_token
                    ? '•••••••• (оставьте пустым)'
                    : '123456:ABC-DEF...'
                }
                className="w-full pl-3 pr-9 py-2 rounded-xl bg-veron-elevated border border-veron-border text-xs font-mono text-veron-text focus:outline-none focus:border-accent"
              />
              <button
                type="button"
                onClick={() => setShowBotToken((v) => !v)}
                className="absolute right-2.5 top-1/2 -translate-y-1/2 text-veron-muted hover:text-veron-text cursor-pointer"
                aria-label="Toggle token visibility"
              >
                {showBotToken ? <EyeOff className="w-3.5 h-3.5" /> : <Eye className="w-3.5 h-3.5" />}
              </button>
            </div>
          </div>

          {/* Telegram User ID */}
          <div className="space-y-1.5">
            <label htmlFor="bridge-user-id" className="text-xs font-medium text-veron-text block">
              {isRu ? 'Ваш Telegram ID' : 'Your Telegram ID'}
            </label>
            <input
              id="bridge-user-id"
              type="text"
              value={telegramUserId}
              onChange={(e) => setTelegramUserId(e.target.value)}
              placeholder="123456789"
              className="w-full px-3 py-2 rounded-xl bg-veron-elevated border border-veron-border text-xs font-mono text-veron-text focus:outline-none focus:border-accent"
            />
          </div>
        </div>

        {/* Language + Primary Action Row */}
        <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
          <div className="flex items-center gap-3">
            <div className="inline-flex rounded-xl p-0.5 bg-veron-elevated border border-veron-borderSubtle">
              {(['ru', 'en'] as const).map((code) => (
                <button
                  key={code}
                  type="button"
                  onClick={() => setBotLang(code)}
                  className={`px-2.5 py-1 rounded-lg text-[11px] font-semibold uppercase transition-colors cursor-pointer ${
                    botLang === code
                      ? 'bg-accent text-accent-fg shadow-sm'
                      : 'text-veron-muted hover:text-veron-text'
                  }`}
                >
                  {code}
                </button>
              ))}
            </div>

            <button
              type="button"
              onClick={() => setShowAdvanced((v) => !v)}
              className="text-[11px] text-veron-muted hover:text-veron-text flex items-center gap-1 transition-colors cursor-pointer"
            >
              <span>{isRu ? 'Дополнительно' : 'Advanced'}</span>
              <ChevronDown
                className={`w-3 h-3 transition-transform ${showAdvanced ? 'rotate-180' : ''}`}
              />
            </button>
          </div>

          <button
            type="submit"
            disabled={installing}
            className="px-4 py-2 rounded-xl bg-accent hover:bg-accent-hover text-accent-fg text-xs font-semibold shadow-sm flex items-center gap-1.5 transition-all disabled:opacity-50 press-scale cursor-pointer"
          >
            <Download className={`w-3.5 h-3.5 ${installing ? 'animate-bounce' : ''}`} />
            <span>
              {installing
                ? isRu
                  ? 'Установка...'
                  : 'Installing...'
                : isInstalled
                  ? isRu
                    ? 'Сохранить и перезапустить'
                    : 'Save & Restart'
                  : isRu
                    ? 'Установить и запустить'
                    : 'Install & Start'}
            </span>
          </button>
        </div>

        {/* Collapsible Advanced Options */}
        {showAdvanced && (
          <div className="pt-3 border-t border-veron-borderSubtle flex flex-wrap items-center gap-4 text-xs">
            <label className="flex items-center gap-2 text-veron-muted">
              <span>{isRu ? 'Таймаут AGY (сек):' : 'AGY timeout (s):'}</span>
              <input
                type="number"
                min={30}
                max={3600}
                value={agyTimeout}
                onChange={(e) => setAgyTimeout(e.target.value)}
                className="w-20 px-2 py-1 rounded-lg bg-veron-elevated border border-veron-border font-mono text-veron-text focus:outline-none focus:border-accent"
              />
            </label>
            <label className="flex items-center gap-2 text-veron-muted cursor-pointer">
              <input
                type="checkbox"
                checked={forceDownload}
                onChange={(e) => setForceDownload(e.target.checked)}
                className="accent-accent"
              />
              <span>{isRu ? 'Перекачать бинарник' : 'Force re-download binary'}</span>
            </label>
          </div>
        )}

        {actionMessage && (
          <div className="rounded-xl bg-veron-success/10 border border-veron-success/30 px-3 py-2 text-xs text-veron-success flex items-center gap-2">
            <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
            <span>{actionMessage}</span>
          </div>
        )}
        {actionError && (
          <div className="rounded-xl bg-veron-dangerSoft border border-veron-danger/30 px-3 py-2 text-xs text-veron-danger flex items-center gap-2">
            <AlertCircle className="w-3.5 h-3.5 shrink-0" />
            <span className="break-words">{actionError}</span>
          </div>
        )}
      </form>

      {/* 3. Server Logs Viewer */}
      {logsOpen && (
        <div className="rounded-2xl bg-veron-card border border-veron-border overflow-hidden">
          <div className="px-4 py-2.5 border-b border-veron-borderSubtle bg-veron-cardHeader flex items-center justify-between">
            <span className="text-xs font-semibold text-veron-text">
              {isRu ? 'Логи veron-bridge (VPS)' : 'veron-bridge Logs (VPS)'}
            </span>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={handleLoadLogs}
                disabled={logsLoading}
                className="text-[11px] text-veron-muted hover:text-veron-text flex items-center gap-1 cursor-pointer"
              >
                <RefreshCw className={`w-3 h-3 ${logsLoading ? 'animate-spin' : ''}`} />
                <span>{isRu ? 'Обновить' : 'Refresh'}</span>
              </button>
              <button
                type="button"
                onClick={() => setLogsOpen(false)}
                className="text-[11px] text-veron-muted hover:text-veron-text cursor-pointer"
              >
                {t.common.close}
              </button>
            </div>
          </div>
          {logsError ? (
            <div className="p-4 text-xs text-veron-danger">{logsError}</div>
          ) : (
            <pre className="p-3.5 text-[11px] font-mono text-veron-muted max-h-72 overflow-auto custom-scrollbar whitespace-pre-wrap break-all bg-veron-bg/60">
              {logsLoading ? '...' : logsText || (isRu ? 'Логов пока нет' : 'No logs yet')}
            </pre>
          )}
        </div>
      )}
    </div>
  );
};
