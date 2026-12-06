import React, { useState, useEffect, useRef, useCallback } from 'react';
import {
  Server,
  Key,
  Edit2,
  Trash2,
  Terminal,
  Plus,
  ArrowLeft,
  RefreshCw,
  AlertCircle,
  Globe,
  User,
  Folder,
  Hash,
  X,
  Cpu,
  CheckCircle2,
} from 'lucide-react';
import { RemoteServer } from '../types';
import {
  connectServer,
  setupServerKey,
  fetchServerBridgeStatus,
  installServerBridge,
  ServerBridgeStatus,
  DEFAULT_PORT,
  DEFAULT_SSH_PORT,
} from '../services/api';
import { useI18n } from '../i18n';
import { useServers } from '../hooks/useServers';
import { loadServers, removeServer, saveServer } from '../services/serverRegistry';

interface ServerDropdownProps {
  isOpen: boolean;
  onClose: () => void;
  activeWorkspaceId: string;
  onSessionConnected?: (sessionId: string) => void;
}

export const ServerDropdown: React.FC<ServerDropdownProps> = ({
  isOpen,
  onClose,
  activeWorkspaceId,
  onSessionConnected,
}) => {
  const { t } = useI18n();
  const servers = useServers();
  const [loading, setLoading] = useState(false);
  const [connectingId, setConnectingId] = useState<string | null>(null);
  const [settingUpKeyId, setSettingUpKeyId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  // Form view state inside popover
  const [isFormOpen, setIsFormOpen] = useState(false);
  const [editingServer, setEditingServer] = useState<RemoteServer | null>(null);

  // Bridge bootstrap view state inside popover
  const [bridgeServer, setBridgeServer] = useState<RemoteServer | null>(null);
  const [bridgeStatus, setBridgeStatus] = useState<ServerBridgeStatus | null>(null);
  const [bridgeLoading, setBridgeLoading] = useState(false);
  const [bridgeInstalling, setBridgeInstalling] = useState(false);
  const [bridgeMessage, setBridgeMessage] = useState<string | null>(null);
  const [bridgeBotToken, setBridgeBotToken] = useState('');
  const [bridgeAllowedIds, setBridgeAllowedIds] = useState('');
  const [bridgeOwnerChat, setBridgeOwnerChat] = useState('');
  const [bridgePinEnv, setBridgePinEnv] = useState(true);

  // Form fields
  const [formName, setFormName] = useState('');
  const [formHost, setFormHost] = useState('');
  const [formPort, setFormPort] = useState<number>(22);
  const [formUser, setFormUser] = useState('root');
  const [formDefaultCwd, setFormDefaultCwd] = useState('');

  const dropdownRef = useRef<HTMLDivElement>(null);

  const reloadServers = useCallback(async () => {
    try {
      setLoading(true);
      setError(null);
      await loadServers({ force: true });
    } catch (err: any) {
      setError(err?.message || t.servers.loadError);
    } finally {
      setLoading(false);
    }
  }, [t.servers.loadError]);

  useEffect(() => {
    if (isOpen) {
      reloadServers();
      setIsFormOpen(false);
      setEditingServer(null);
      setBridgeServer(null);
      setBridgeStatus(null);
      setBridgeMessage(null);
    }
  }, [isOpen, reloadServers]);

  // Outside click listener
  useEffect(() => {
    if (!isOpen) return;
    const handleOutsideClick = (e: MouseEvent) => {
      if (dropdownRef.current && !dropdownRef.current.contains(e.target as Node)) {
        onClose();
      }
    };
    const timer = setTimeout(() => {
      document.addEventListener('mousedown', handleOutsideClick);
    }, 10);
    return () => {
      clearTimeout(timer);
      document.removeEventListener('mousedown', handleOutsideClick);
    };
  }, [isOpen, onClose]);

  // Esc key listener
  useEffect(() => {
    if (!isOpen) return;
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        if (bridgeServer) {
          setBridgeServer(null);
        } else if (isFormOpen) {
          setIsFormOpen(false);
        } else {
          onClose();
        }
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [isOpen, isFormOpen, bridgeServer, onClose]);

  const handleOpenAddForm = () => {
    setEditingServer(null);
    setFormName('');
    setFormHost('');
    setFormPort(22);
    setFormUser('root');
    setFormDefaultCwd('');
    setError(null);
    setIsFormOpen(true);
  };

  const handleOpenEditForm = (srv: RemoteServer) => {
    setEditingServer(srv);
    setFormName(srv.name);
    setFormHost(srv.host);
    setFormPort(srv.port || DEFAULT_SSH_PORT);
    setFormUser(srv.user);
    setFormDefaultCwd(srv.default_cwd || '');
    setError(null);
    setIsFormOpen(true);
  };

  const handleSaveForm = async (e: React.FormEvent) => {
    e.preventDefault();
    const hostTrimmed = formHost.trim();
    if (!hostTrimmed) {
      setError(t.servers.requiredHost);
      return;
    }

    try {
      setLoading(true);
      setError(null);

      const payload: Partial<RemoteServer> = {
        id: editingServer?.id || '',
        name: formName.trim() || `${formUser.trim() || 'user'}@${hostTrimmed}`,
        host: hostTrimmed,
        port: Number(formPort) || DEFAULT_SSH_PORT,
        user: formUser.trim() || 'root',
        default_cwd: formDefaultCwd.trim() || undefined,
        reverse_tunnel: editingServer?.reverse_tunnel ?? true,
        reverse_port: editingServer?.reverse_port || DEFAULT_PORT,
        forward_ports: editingServer?.forward_ports || [],
        init_cmd: editingServer?.init_cmd || undefined,
      };

      await saveServer(payload);
      setIsFormOpen(false);
      setEditingServer(null);
    } catch (err: any) {
      setError(err?.message || t.servers.saveError);
    } finally {
      setLoading(false);
    }
  };

  const handleDelete = async (id: string, name: string) => {
    const confirmMsg = t.servers.deleteConfirm.replace('{name}', name);
    if (!confirm(confirmMsg)) return;
    try {
      setLoading(true);
      await removeServer(id);
    } catch (err: any) {
      setError(err?.message || t.servers.deleteError);
    } finally {
      setLoading(false);
    }
  };

  const handleConnect = async (srv: RemoteServer) => {
    try {
      setConnectingId(srv.id);
      setError(null);

      const session = await connectServer(srv.id, {
        workspace_id: activeWorkspaceId,
        name: `[SSH] ${srv.name}`,
      });

      if (onSessionConnected) {
        onSessionConnected(session.id);
      }
      onClose();
    } catch (err: any) {
      setError(err?.message || t.servers.connectError);
    } finally {
      setConnectingId(null);
    }
  };

  const handleSetupKey = async (srv: RemoteServer) => {
    try {
      setSettingUpKeyId(srv.id);
      setError(null);

      const session = await setupServerKey(srv.id, activeWorkspaceId);
      if (onSessionConnected) {
        onSessionConnected(session.id);
      }
      onClose();
    } catch (err: any) {
      setError(err?.message || t.servers.keySetupError);
    } finally {
      setSettingUpKeyId(null);
    }
  };

  const handleOpenBridge = async (srv: RemoteServer) => {
    setBridgeServer(srv);
    setBridgeStatus(null);
    setBridgeMessage(null);
    setBridgeBotToken('');
    setBridgeAllowedIds('');
    setBridgeOwnerChat('');
    setBridgePinEnv(true);
    setError(null);
    setBridgeLoading(true);
    try {
      const st = await fetchServerBridgeStatus(srv.id);
      setBridgeStatus(st);
    } catch (err: any) {
      setError(err?.message || 'Failed to inspect veron-bridge');
    } finally {
      setBridgeLoading(false);
    }
  };

  const handleInstallBridge = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!bridgeServer || bridgeInstalling) return;
    setBridgeInstalling(true);
    setError(null);
    setBridgeMessage(null);
    try {
      const res = await installServerBridge(bridgeServer.id, {
        telegram_bot_token: bridgeBotToken.trim() || undefined,
        allowed_user_ids: bridgeAllowedIds.trim() || undefined,
        owner_chat_id: bridgeOwnerChat.trim() || undefined,
        start_service: true,
        pin_configs: bridgePinEnv,
      });
      setBridgeMessage(res.message);
      setBridgeBotToken('');
      const st = await fetchServerBridgeStatus(bridgeServer.id);
      setBridgeStatus(st);
    } catch (err: any) {
      setError(err?.message || 'Failed to install veron-bridge');
    } finally {
      setBridgeInstalling(false);
    }
  };

  if (!isOpen) return null;

  return (
    <div
      ref={dropdownRef}
      className="absolute right-0 top-full mt-2 z-50 w-96 max-w-[calc(100vw-2rem)] rounded-2xl bg-veron-elevated/95 backdrop-blur-md border border-veron-border shadow-pop overflow-hidden flex flex-col text-veron-text select-none animate-dropdown-in"
    >
      {/* Header bar */}
      <div className="h-10 px-3.5 flex items-center justify-between border-b border-veron-borderSubtle bg-veron-cardHeader/90 shrink-0">
        <div className="flex items-center gap-2 min-w-0">
          <Server className="w-3.5 h-3.5 text-accent shrink-0" />
          <span className="text-[11px] font-semibold tracking-wider uppercase font-mono text-veron-text truncate">
            {bridgeServer
              ? `${t.servers.bridgeTitle} · ${bridgeServer.name}`
              : isFormOpen
              ? editingServer
                ? t.servers.editServerTitle
                : t.servers.newServerTitle
              : t.servers.title}
          </span>
          {!isFormOpen && !bridgeServer && (
            <span className="text-[10px] font-mono text-veron-muted">
              ({servers.length})
            </span>
          )}
        </div>

        <div className="flex items-center gap-1">
          {!isFormOpen && !bridgeServer && (
            <button
              type="button"
              onClick={reloadServers}
              disabled={loading}
              title={t.servers.refresh}
              className="p-1 rounded-lg text-veron-muted hover:text-veron-text hover:bg-veron-hover transition-colors press-scale"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin text-accent' : ''}`} />
            </button>
          )}
          <button
            type="button"
            onClick={onClose}
            title={t.servers.close}
            className="p-1 rounded-lg text-veron-muted hover:text-veron-text hover:bg-veron-hover transition-colors press-scale"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {/* Error Banner */}
      {error && (
        <div className="px-3.5 py-2 bg-veron-dangerSoft border-b border-veron-danger/30 flex items-center gap-2 text-xs text-veron-danger shrink-0">
          <AlertCircle className="w-3.5 h-3.5 shrink-0" />
          <span className="truncate">{error}</span>
        </div>
      )}

      {/* Main Body */}
      {bridgeServer ? (
        <form onSubmit={handleInstallBridge} className="p-3.5 space-y-3">
          {bridgeLoading ? (
            <div className="py-6 flex flex-col items-center justify-center gap-2 text-xs text-veron-muted">
              <RefreshCw className="w-4 h-4 animate-spin text-accent" />
              <span>{t.servers.bridgeChecking}</span>
            </div>
          ) : (
            <>
              <div className="p-2.5 rounded-xl bg-veron-card border border-veron-border space-y-1.5 text-xs">
                <div className="flex items-center justify-between">
                  <span className="text-veron-muted">veron-bridge</span>
                  <span
                    className={`font-mono text-[11px] px-2 py-0.5 rounded-md ${
                      bridgeStatus?.installed
                        ? 'bg-veron-success/15 text-veron-success'
                        : 'bg-veron-control text-veron-muted'
                    }`}
                  >
                    {bridgeStatus?.installed
                      ? bridgeStatus.version || t.servers.bridgeInstalled
                      : t.servers.bridgeNotInstalled}
                  </span>
                </div>
                <div className="flex items-center justify-between">
                  <span className="text-veron-muted">{t.servers.bridgeServiceLabel}</span>
                  <span className="font-mono text-[11px] text-veron-text">
                    {bridgeStatus?.service_active || 'unknown'}
                  </span>
                </div>
              </div>

              {bridgeStatus && !bridgeStatus.local_binary_available && (
                <div className="p-2.5 rounded-xl bg-veron-warning/10 border border-veron-warning/30 text-[11px] text-veron-warning">
                  {t.servers.bridgeBinaryMissing}
                </div>
              )}

              {bridgeMessage && (
                <div className="p-2.5 rounded-xl bg-veron-success/10 border border-veron-success/30 flex items-center gap-2 text-[11px] text-veron-success">
                  <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
                  <span>{bridgeMessage}</span>
                </div>
              )}

              <div className="space-y-2">
                <div>
                  <label className="block text-[11px] font-medium text-veron-text mb-1">
                    {t.servers.bridgeTokenLabel}
                  </label>
                  <input
                    type="password"
                    value={bridgeBotToken}
                    onChange={(e) => setBridgeBotToken(e.target.value)}
                    placeholder="123456:ABC-DEF..."
                    className="w-full px-3 py-1.5 bg-veron-bg border border-veron-border rounded-xl text-xs text-veron-text placeholder-veron-muted focus:outline-none focus:border-accent font-mono"
                  />
                </div>

                <div className="grid grid-cols-2 gap-2">
                  <div>
                    <label className="block text-[11px] font-medium text-veron-text mb-1">
                      {t.servers.bridgeAllowedIdsLabel}
                    </label>
                    <input
                      type="text"
                      value={bridgeAllowedIds}
                      onChange={(e) => setBridgeAllowedIds(e.target.value)}
                      placeholder="123456789"
                      className="w-full px-3 py-1.5 bg-veron-bg border border-veron-border rounded-xl text-xs text-veron-text placeholder-veron-muted focus:outline-none focus:border-accent font-mono"
                    />
                  </div>
                  <div>
                    <label className="block text-[11px] font-medium text-veron-text mb-1">
                      {t.servers.bridgeOwnerChatLabel}
                    </label>
                    <input
                      type="text"
                      value={bridgeOwnerChat}
                      onChange={(e) => setBridgeOwnerChat(e.target.value)}
                      placeholder="123456789"
                      className="w-full px-3 py-1.5 bg-veron-bg border border-veron-border rounded-xl text-xs text-veron-text placeholder-veron-muted focus:outline-none focus:border-accent font-mono"
                    />
                  </div>
                </div>
                <p className="text-[10px] text-veron-muted">{t.servers.bridgeKeepExistingHint}</p>

                <label className="flex items-center gap-2 cursor-pointer text-[11px] text-veron-muted pt-0.5">
                  <input
                    type="checkbox"
                    checked={bridgePinEnv}
                    onChange={(e) => setBridgePinEnv(e.target.checked)}
                    className="accent-accent"
                  />
                  <span>{t.servers.bridgePinEnvLabel}</span>
                </label>
              </div>
            </>
          )}

          <div className="flex items-center justify-between pt-2 border-t border-veron-borderSubtle">
            <button
              type="button"
              onClick={() => {
                setBridgeServer(null);
                setError(null);
              }}
              className="h-7 px-2.5 rounded-xl bg-veron-control hover:bg-veron-controlHover border border-veron-border text-xs text-veron-muted hover:text-veron-text flex items-center gap-1 transition-colors"
            >
              <ArrowLeft className="w-3.5 h-3.5" />
              <span>{t.servers.back}</span>
            </button>

            <button
              type="submit"
              disabled={bridgeLoading || bridgeInstalling || (bridgeStatus !== null && !bridgeStatus.local_binary_available)}
              className="h-7 px-3 rounded-xl bg-accent hover:brightness-110 text-accent-fg font-semibold text-xs flex items-center gap-1.5 transition-all press-scale disabled:opacity-50"
            >
              <Cpu className={`w-3.5 h-3.5 ${bridgeInstalling ? 'animate-spin' : ''}`} />
              <span>
                {bridgeInstalling
                  ? t.servers.bridgeInstalling
                  : bridgeStatus?.installed
                  ? t.servers.bridgeUpdateBtn
                  : t.servers.bridgeInstallBtn}
              </span>
            </button>
          </div>
        </form>
      ) : isFormOpen ? (
        /* Streamlined Add/Edit Form */
        <form onSubmit={handleSaveForm} className="p-3.5 space-y-3">
          <div>
            <label className="block text-[11px] font-medium text-veron-text mb-1">
              {t.servers.serverName}
            </label>
            <input
              type="text"
              value={formName}
              onChange={(e) => setFormName(e.target.value)}
              placeholder={t.servers.serverNamePlaceholder}
              className="w-full px-3 py-1.5 bg-veron-bg border border-veron-border rounded-xl text-xs text-veron-text placeholder-veron-muted focus:outline-none focus:border-accent font-mono transition-colors"
            />
          </div>

          <div className="grid grid-cols-4 gap-2">
            <div className="col-span-3">
              <label className="block text-[11px] font-medium text-veron-text mb-1">
                {t.servers.serverHost} <span className="text-accent">*</span>
              </label>
              <div className="relative">
                <input
                  type="text"
                  required
                  autoFocus
                  value={formHost}
                  onChange={(e) => {
                    const val = e.target.value;
                    setFormHost(val);
                    if (!formName || formName.includes('@')) {
                      setFormName(val ? `${formUser || 'root'}@${val}` : '');
                    }
                  }}
                  placeholder={t.servers.serverHostPlaceholder}
                  className="w-full pl-8 pr-3 py-1.5 bg-veron-bg border border-veron-border rounded-xl text-xs text-veron-text placeholder-veron-muted focus:outline-none focus:border-accent font-mono transition-colors"
                />
                <Globe className="w-3.5 h-3.5 text-veron-muted absolute left-2.5 top-1/2 -translate-y-1/2" />
              </div>
            </div>

            <div className="col-span-1">
              <label className="block text-[11px] font-medium text-veron-text mb-1">
                {t.servers.serverPort}
              </label>
              <div className="relative">
                <input
                  type="number"
                  min={1}
                  max={65535}
                  value={formPort}
                  onChange={(e) => setFormPort(e.target.value ? Math.max(1, Math.min(65535, Number(e.target.value))) : 22)}
                  placeholder="22"
                  className="w-full pl-7 pr-2 py-1.5 bg-veron-bg border border-veron-border rounded-xl text-xs text-veron-text placeholder-veron-muted focus:outline-none focus:border-accent font-mono transition-colors"
                />
                <Hash className="w-3 h-3 text-veron-muted absolute left-2 top-1/2 -translate-y-1/2" />
              </div>
            </div>
          </div>

          <div className="grid grid-cols-2 gap-2">
            <div>
              <label className="block text-[11px] font-medium text-veron-text mb-1">
                {t.servers.serverUser}
              </label>
              <div className="relative">
                <input
                  type="text"
                  value={formUser}
                  onChange={(e) => {
                    const val = e.target.value;
                    setFormUser(val);
                    if (!formName || formName.includes('@')) {
                      setFormName(formHost ? `${val}@${formHost}` : '');
                    }
                  }}
                  placeholder={t.servers.serverUserPlaceholder}
                  className="w-full pl-8 pr-3 py-1.5 bg-veron-bg border border-veron-border rounded-xl text-xs text-veron-text placeholder-veron-muted focus:outline-none focus:border-accent font-mono transition-colors"
                />
                <User className="w-3.5 h-3.5 text-veron-muted absolute left-2.5 top-1/2 -translate-y-1/2" />
              </div>
            </div>

            <div>
              <label className="block text-[11px] font-medium text-veron-text mb-1">
                {t.servers.serverCwd}
              </label>
              <div className="relative">
                <input
                  type="text"
                  value={formDefaultCwd}
                  onChange={(e) => setFormDefaultCwd(e.target.value)}
                  placeholder={t.servers.serverCwdPlaceholder}
                  className="w-full pl-8 pr-3 py-1.5 bg-veron-bg border border-veron-border rounded-xl text-xs text-veron-text placeholder-veron-muted focus:outline-none focus:border-accent font-mono transition-colors"
                />
                <Folder className="w-3.5 h-3.5 text-veron-muted absolute left-2.5 top-1/2 -translate-y-1/2" />
              </div>
            </div>
          </div>

          <div className="flex items-center justify-between pt-2 border-t border-veron-borderSubtle">
            <button
              type="button"
              onClick={() => setIsFormOpen(false)}
              className="flex items-center gap-1 text-xs text-veron-muted hover:text-veron-text transition-colors py-1 px-2 rounded-xl hover:bg-veron-hover press-scale"
            >
              <ArrowLeft className="w-3.5 h-3.5" />
              <span>{t.servers.back}</span>
            </button>

            <button
              type="submit"
              disabled={loading}
              className="px-4 py-1.5 rounded-xl text-xs font-semibold bg-accent hover:brightness-110 text-accent-fg transition-all press-scale shadow-sm disabled:opacity-50"
            >
              {loading ? t.servers.saving : editingServer ? t.servers.save : t.servers.addServer}
            </button>
          </div>
        </form>
      ) : (
        /* Server List */
        <>
          <div className="max-h-[340px] overflow-y-auto px-3 py-2.5 space-y-2 custom-scrollbar">
            {servers.length === 0 ? (
              <div className="text-center py-7 px-3 rounded-xl border border-dashed border-veron-borderSubtle bg-veron-bg/40">
                <Server className="w-6 h-6 text-veron-faint mx-auto mb-1.5" />
                <p className="text-xs text-veron-text font-medium">{t.servers.emptyTitle}</p>
                <p className="text-[11px] text-veron-muted mt-0.5">
                  {t.servers.emptyDesc}
                </p>
              </div>
            ) : (
              servers.map((srv) => {
                const isConnecting = connectingId === srv.id;
                const isSettingKey = settingUpKeyId === srv.id;

                return (
                  <div
                    key={srv.id}
                    className="p-3 rounded-xl bg-veron-card border border-veron-borderSubtle hover:border-accent/40 transition-all flex flex-col gap-2 group shadow-sm"
                  >
                    {/* Top Row: Server Name, Key/Pwd Badge, and Management Actions */}
                    <div className="flex items-center justify-between gap-2 min-w-0">
                      <div className="flex items-center gap-1.5 min-w-0">
                        <span className="text-xs font-semibold text-veron-text truncate">
                          {srv.name}
                        </span>
                        {srv.key_path ? (
                          <span
                            title={`SSH key: ${srv.key_path}`}
                            className="text-[9px] font-mono px-1.5 py-0.5 rounded bg-veron-success/10 text-veron-success border border-veron-success/20 shrink-0"
                          >
                            key
                          </span>
                        ) : (
                          <span
                            title="Password login"
                            className="text-[9px] font-mono px-1.5 py-0.5 rounded bg-veron-elevated text-veron-muted border border-veron-border shrink-0"
                          >
                            pwd
                          </span>
                        )}
                      </div>

                      {/* Header quick buttons: Edit & Delete */}
                      <div className="flex items-center gap-0.5 shrink-0 opacity-80 group-hover:opacity-100 transition-opacity">
                        <button
                          type="button"
                          onClick={() => handleOpenEditForm(srv)}
                          title={t.common.edit}
                          className="w-6 h-6 rounded flex items-center justify-center text-veron-muted hover:text-veron-text hover:bg-veron-hover transition-colors press-scale"
                        >
                          <Edit2 className="w-3.5 h-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() => handleDelete(srv.id, srv.name)}
                          title={t.common.delete}
                          className="w-6 h-6 rounded flex items-center justify-center text-veron-muted hover:text-veron-danger hover:bg-veron-dangerSoft transition-colors press-scale"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    </div>

                    {/* Middle: Host & User Details */}
                    <div className="text-[11px] font-mono text-veron-muted truncate">
                      {srv.user}@{srv.host}{srv.port && srv.port !== 22 ? `:${srv.port}` : ''}
                      {srv.default_cwd ? ` • ${srv.default_cwd}` : ''}
                    </div>

                    {/* Bottom Row: Key & Bridge buttons on left, Connect button on right */}
                    <div className="flex items-center justify-between gap-1.5 pt-2 border-t border-veron-borderSubtle">
                      <div className="flex items-center gap-1.5">
                        {/* SSH Key Setup / Status button */}
                        <button
                          type="button"
                          onClick={() => handleSetupKey(srv)}
                          disabled={isSettingKey || isConnecting}
                          title={srv.key_path ? t.servers.updateKeyTooltip : t.servers.setupKeyTooltip}
                          className={`h-7 px-2 rounded-xl border flex items-center gap-1.5 text-[11px] font-medium transition-all press-scale disabled:opacity-50 ${
                            srv.key_path
                              ? 'bg-veron-bg hover:bg-veron-elevated text-veron-success/90 hover:text-veron-success border-veron-success/25'
                              : 'bg-veron-warning/10 hover:bg-veron-warning/20 text-veron-warning border-veron-warning/30'
                          }`}
                        >
                          <Key className={`w-3.5 h-3.5 ${isSettingKey ? 'animate-spin' : ''}`} />
                          <span>
                            {isSettingKey
                              ? t.servers.connecting
                              : srv.key_path
                              ? t.servers.keyActive
                              : t.servers.setupKey}
                          </span>
                        </button>

                        {/* veron-bridge Bootstrap / Status button */}
                        <button
                          type="button"
                          onClick={() => handleOpenBridge(srv)}
                          disabled={isSettingKey || isConnecting}
                          title={t.servers.bridgeTitle}
                          className="h-7 px-2 rounded-xl border border-veron-border bg-veron-bg hover:bg-veron-elevated text-veron-muted hover:text-veron-text flex items-center gap-1 text-[11px] font-medium transition-all press-scale disabled:opacity-50"
                        >
                          <Cpu className="w-3.5 h-3.5 text-accent" />
                          <span>{t.servers.bridgeBtn}</span>
                        </button>
                      </div>

                      {/* Primary Open/Connect Button - Refined industrial accent styling */}
                      <button
                        type="button"
                        onClick={() => handleConnect(srv)}
                        disabled={isConnecting || isSettingKey}
                        title={t.servers.connect}
                        className="h-7 px-3.5 rounded-xl bg-accent hover:brightness-110 text-accent-fg font-semibold text-xs flex items-center gap-1.5 transition-all press-scale shadow-sm disabled:opacity-50"
                      >
                        <Terminal className="w-3.5 h-3.5" />
                        <span>{isConnecting ? t.servers.connecting : t.servers.connect}</span>
                      </button>
                    </div>
                  </div>
                );
              })
            )}
          </div>

          {/* Footer Add Button */}
          <div className="p-2.5 border-t border-veron-borderSubtle bg-veron-cardHeader/50">
            <button
              type="button"
              onClick={handleOpenAddForm}
              className="w-full py-2 px-3 rounded-xl bg-accent hover:brightness-110 text-accent-fg font-semibold text-xs flex items-center justify-center gap-1.5 transition-all press-scale shadow-sm"
            >
              <Plus className="w-4 h-4" />
              <span>{t.servers.addServer}</span>
            </button>
          </div>
        </>
      )}
    </div>
  );
};
