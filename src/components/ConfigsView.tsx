import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  AlertTriangle,
  Check,
  Copy,
  Eye,
  EyeOff,
  FileCode2,
  HardDrive,
  Lock,
  Pencil,
  Plus,
  RefreshCw,
  RotateCcw,
  Save,
  Server,
  Shield,
  Trash2,
  WrapText,
  X,
} from 'lucide-react';
import {
  ConfigContentResponse,
  ConfigFormat,
  NamedConfig,
  RemoteServer,
} from '../types';
import {
  ConfigConflictError,
  deleteConfigEntry,
  fetchConfigContent,
  fetchConfigs,
  restartConfigService,
  saveConfigContent,
  saveConfigEntry,
} from '../services/api';
import { useServers } from '../hooks/useServers';
import { loadServers } from '../services/serverRegistry';
import { useI18n } from '../i18n';
import { PageHeader } from './ui/PageHeader';
import { EmptyState } from './ui/EmptyState';
import { BackButton } from './ui/BackButton';
import { SearchField } from './ui/SearchField';
import { ConfigCodeEditor } from './ConfigCodeEditor';

export interface ConfigsViewProps {
  onBackToTerminal: () => void;
  onToast: (msg: string) => void;
  fontSize?: number;
  lineHeight?: number;
}

interface ConfigFormState {
  id?: string;
  name: string;
  server_id: string; // '' = local
  path: string;
  format: ConfigFormat;
  is_secret: boolean;
  restart_service: string;
  restart_user_unit: boolean;
  description: string;
}

const FORMAT_OPTIONS: { value: ConfigFormat; label: string }[] = [
  { value: 'auto', label: 'Auto' },
  { value: 'markdown', label: 'Markdown' },
  { value: 'json', label: 'JSON' },
  { value: 'yaml', label: 'YAML' },
  { value: 'toml', label: 'TOML' },
  { value: 'dotenv', label: '.env' },
  { value: 'shell', label: 'Shell' },
  { value: 'text', label: 'Plain Text' },
];

const EMPTY_FORM: ConfigFormState = {
  name: '',
  server_id: '',
  path: '',
  format: 'auto',
  is_secret: false,
  restart_service: '',
  restart_user_unit: true,
  description: '',
};

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export const ConfigsView: React.FC<ConfigsViewProps> = ({
  onBackToTerminal,
  onToast,
  fontSize = 13,
  lineHeight = 1.55,
}) => {
  const { t, interpolate } = useI18n();
  const servers = useServers();

  const [configs, setConfigs] = useState<NamedConfig[]>([]);
  const [isLoadingList, setIsLoadingList] = useState(true);
  const [searchQuery, setSearchQuery] = useState('');
  const [serverFilter, setServerFilter] = useState<string>('all'); // 'all' | 'local' | server.id

  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [fileState, setFileState] = useState<ConfigContentResponse | null>(null);
  const [draftContent, setDraftContent] = useState<string>('');
  const [isLoadingContent, setIsLoadingContent] = useState(false);
  const [contentError, setContentError] = useState<string | null>(null);
  const [isSaving, setIsSaving] = useState(false);
  const [isRestarting, setIsRestarting] = useState(false);
  const [conflictState, setConflictState] = useState<{ message: string; currentSha: string } | null>(null);
  const [createBackup, setCreateBackup] = useState(true);
  const [wordWrap, setWordWrap] = useState(true);
  const [isSecretRevealed, setIsSecretRevealed] = useState(false);
  const [copiedPath, setCopiedPath] = useState(false);

  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [isFormOpen, setIsFormOpen] = useState(false);
  const [formState, setFormState] = useState<ConfigFormState>(EMPTY_FORM);
  const [isSubmittingForm, setIsSubmittingForm] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);

  const serverById = useMemo(() => {
    const map = new Map<string, RemoteServer>();
    for (const s of servers) map.set(s.id, s);
    return map;
  }, [servers]);

  const selectedConfig = useMemo(
    () => configs.find((c) => c.id === selectedId) ?? null,
    [configs, selectedId]
  );

  const isDirty = useMemo(() => {
    if (!selectedConfig || !fileState) return false;
    return draftContent !== fileState.content;
  }, [selectedConfig, fileState, draftContent]);

  const refreshConfigs = useCallback(async () => {
    setIsLoadingList(true);
    try {
      const list = await fetchConfigs();
      setConfigs(list);
      setSelectedId((prev) => {
        if (prev && list.some((c) => c.id === prev)) return prev;
        return list[0]?.id ?? null;
      });
    } catch (err) {
      onToast(err instanceof Error ? err.message : t.configs.loadError);
    } finally {
      setIsLoadingList(false);
    }
  }, [onToast, t.configs.loadError]);

  useEffect(() => {
    loadServers().catch(() => {});
    refreshConfigs();
  }, [refreshConfigs]);

  const loadSelectedContent = useCallback(
    async (configId: string) => {
      setIsLoadingContent(true);
      setContentError(null);
      setConflictState(null);
      setIsSecretRevealed(false);
      try {
        const res = await fetchConfigContent(configId);
        setFileState(res);
        setDraftContent(res.content);
      } catch (err) {
        setFileState(null);
        setDraftContent('');
        setContentError(err instanceof Error ? err.message : t.configs.loadFileError);
      } finally {
        setIsLoadingContent(false);
      }
    },
    [t.configs.loadFileError]
  );

  useEffect(() => {
    if (!selectedId) {
      setFileState(null);
      setDraftContent('');
      setContentError(null);
      setConflictState(null);
      return;
    }
    loadSelectedContent(selectedId);
  }, [selectedId, loadSelectedContent]);

  const filteredConfigs = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return configs.filter((cfg) => {
      if (serverFilter === 'local' && cfg.server_id) return false;
      if (serverFilter !== 'all' && serverFilter !== 'local' && cfg.server_id !== serverFilter) {
        return false;
      }
      if (!q) return true;
      const srvName = cfg.server_id ? serverById.get(cfg.server_id)?.name ?? '' : 'local';
      return (
        cfg.name.toLowerCase().includes(q) ||
        cfg.path.toLowerCase().includes(q) ||
        srvName.toLowerCase().includes(q) ||
        (cfg.description ?? '').toLowerCase().includes(q)
      );
    });
  }, [configs, searchQuery, serverFilter, serverById]);

  const handleSelectConfig = (id: string) => {
    if (id === selectedId) return;
    if (isDirty && !window.confirm(t.configs.unsavedSwitchConfirm)) {
      return;
    }
    setConfirmDeleteId(null);
    setSelectedId(id);
  };

  const handleSave = useCallback(
    async (opts?: { force?: boolean; restartAfter?: boolean }) => {
      if (!selectedConfig || isSaving) return;
      if (selectedConfig.is_secret && !isSecretRevealed && fileState?.exists) return;

      setIsSaving(true);
      setConflictState(null);
      try {
        const expectedSha = opts?.force ? null : fileState?.sha256 || null;
        const saved = await saveConfigContent(selectedConfig.id, {
          content: draftContent,
          expected_sha256: expectedSha,
          create_backup: createBackup,
        });
        setFileState({
          content: draftContent,
          sha256: saved.sha256,
          size: saved.size,
          exists: true,
          resolved_path: saved.resolved_path,
          mode: selectedConfig.is_secret ? '0600' : fileState?.mode ?? null,
        });
        onToast(
          saved.backup_path
            ? interpolate(t.configs.savedWithBackup, { name: selectedConfig.name })
            : interpolate(t.configs.savedToast, { name: selectedConfig.name })
        );

        if (opts?.restartAfter && selectedConfig.restart_service) {
          setIsRestarting(true);
          try {
            const r = await restartConfigService(selectedConfig.id);
            if (r.success) {
              onToast(interpolate(t.configs.restartedToast, { service: r.service }));
            } else {
              onToast(r.stderr.trim() || interpolate(t.configs.restartFailed, { service: r.service }));
            }
          } catch (err) {
            onToast(err instanceof Error ? err.message : t.configs.restartError);
          } finally {
            setIsRestarting(false);
          }
        }
      } catch (err) {
        if (err instanceof ConfigConflictError) {
          setConflictState({ message: err.message, currentSha: err.currentSha256 });
          onToast(t.configs.conflictToast);
        } else {
          onToast(err instanceof Error ? err.message : t.configs.saveError);
        }
      } finally {
        setIsSaving(false);
      }
    },
    [
      selectedConfig,
      isSaving,
      isSecretRevealed,
      fileState,
      draftContent,
      createBackup,
      onToast,
      interpolate,
      t.configs,
    ]
  );

  const handleRestartOnly = async () => {
    if (!selectedConfig?.restart_service || isRestarting) return;
    setIsRestarting(true);
    try {
      const r = await restartConfigService(selectedConfig.id);
      if (r.success) {
        onToast(interpolate(t.configs.restartedToast, { service: r.service }));
      } else {
        onToast(r.stderr.trim() || interpolate(t.configs.restartFailed, { service: r.service }));
      }
    } catch (err) {
      onToast(err instanceof Error ? err.message : t.configs.restartError);
    } finally {
      setIsRestarting(false);
    }
  };

  const handleCopyPath = async () => {
    const target = fileState?.resolved_path || selectedConfig?.path;
    if (!target) return;
    try {
      await navigator.clipboard.writeText(target);
      setCopiedPath(true);
      setTimeout(() => setCopiedPath(false), 1800);
    } catch {
      onToast(t.configs.copyError);
    }
  };

  const openCreateModal = () => {
    setFormState({
      ...EMPTY_FORM,
      server_id: serverFilter !== 'all' && serverFilter !== 'local' ? serverFilter : '',
    });
    setFormError(null);
    setIsFormOpen(true);
  };

  const openEditModal = (cfg: NamedConfig) => {
    setFormState({
      id: cfg.id,
      name: cfg.name,
      server_id: cfg.server_id ?? '',
      path: cfg.path,
      format: (cfg.format as ConfigFormat) || 'auto',
      is_secret: cfg.is_secret,
      restart_service: cfg.restart_service ?? '',
      restart_user_unit: cfg.restart_user_unit ?? true,
      description: cfg.description ?? '',
    });
    setFormError(null);
    setIsFormOpen(true);
  };

  const handleSubmitForm = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!formState.name.trim()) {
      setFormError(t.configs.nameRequired);
      return;
    }
    if (!formState.path.trim()) {
      setFormError(t.configs.pathRequired);
      return;
    }

    setIsSubmittingForm(true);
    setFormError(null);
    try {
      const saved = await saveConfigEntry({
        id: formState.id,
        name: formState.name.trim(),
        server_id: formState.server_id || null,
        path: formState.path.trim(),
        format: formState.format,
        is_secret: formState.is_secret,
        restart_service: formState.restart_service.trim() || null,
        restart_user_unit: formState.restart_user_unit,
        description: formState.description.trim() || null,
      });
      setConfigs((prev) => {
        const idx = prev.findIndex((c) => c.id === saved.id);
        if (idx >= 0) {
          const next = [...prev];
          next[idx] = saved;
          return next;
        }
        return [...prev, saved];
      });
      setSelectedId(saved.id);
      setIsFormOpen(false);
      onToast(interpolate(t.configs.entrySavedToast, { name: saved.name }));
    } catch (err) {
      setFormError(err instanceof Error ? err.message : t.configs.entrySaveError);
    } finally {
      setIsSubmittingForm(false);
    }
  };

  const handleDeleteEntry = async (id: string) => {
    try {
      await deleteConfigEntry(id);
      setConfigs((prev) => {
        const next = prev.filter((c) => c.id !== id);
        if (selectedId === id) {
          setSelectedId(next[0]?.id ?? null);
        }
        return next;
      });
      setConfirmDeleteId(null);
      onToast(t.configs.entryDeletedToast);
    } catch (err) {
      onToast(err instanceof Error ? err.message : t.configs.entryDeleteError);
    }
  };

  const selectedServerName = selectedConfig?.server_id
    ? serverById.get(selectedConfig.server_id)?.name ?? t.configs.unknownServer
    : t.configs.localMachine;

  const isMasked = Boolean(selectedConfig?.is_secret && !isSecretRevealed && fileState?.exists);

  return (
    <div className="fixed inset-0 left-[52px] z-20 flex flex-col bg-veron-bg text-veron-text animate-fade-in">
      <PageHeader
        leading={<BackButton onClick={onBackToTerminal} label={t.configs.backToTerminal} />}
        icon={<FileCode2 className="w-4 h-4" />}
        title={t.configs.title}
        subtitle={t.configs.subtitle}
        badge={
          <span className="v-chip">
            {configs.length}
          </span>
        }
        actions={
          <>
            <button
              type="button"
              onClick={refreshConfigs}
              className="v-btn"
              title={t.configs.refreshList}
            >
              <RefreshCw className={`w-3.5 h-3.5 ${isLoadingList ? 'animate-spin' : ''}`} />
              <span>{t.configs.refreshList}</span>
            </button>
            <button
              type="button"
              onClick={openCreateModal}
              className="v-btn-accent"
            >
              <Plus className="w-3.5 h-3.5" />
              <span>{t.configs.addConfig}</span>
            </button>
          </>
        }
      />

      <div className="flex-1 flex min-h-0 overflow-hidden">
        {/* Left Sidebar: Named Config Registry */}
        <aside className="w-72 sm:w-80 border-r border-veron-border bg-veron-sidebar flex flex-col shrink-0 min-h-0">
          <div className="p-3 border-b border-veron-borderSubtle space-y-2.5">
            <SearchField
              value={searchQuery}
              onChange={setSearchQuery}
              placeholder={t.configs.searchPlaceholder}
            />

            {/* Server Filter Pills */}
            <div className="flex items-center gap-1.5 overflow-x-auto no-scrollbar pb-0.5">
              <button
                type="button"
                onClick={() => setServerFilter('all')}
                className={`px-2.5 py-1 rounded-lg text-[11px] font-medium transition-colors shrink-0 ${
                  serverFilter === 'all'
                    ? 'bg-accent/15 text-accent border border-accent/30'
                    : 'bg-veron-control text-veron-muted hover:text-veron-text border border-transparent'
                }`}
              >
                {t.configs.filterAll}
              </button>
              <button
                type="button"
                onClick={() => setServerFilter('local')}
                className={`px-2.5 py-1 rounded-lg text-[11px] font-medium transition-colors shrink-0 flex items-center gap-1 ${
                  serverFilter === 'local'
                    ? 'bg-accent/15 text-accent border border-accent/30'
                    : 'bg-veron-control text-veron-muted hover:text-veron-text border border-transparent'
                }`}
              >
                <HardDrive className="w-3 h-3" />
                <span>{t.configs.localMachine}</span>
              </button>
              {servers.map((srv) => (
                <button
                  key={srv.id}
                  type="button"
                  onClick={() => setServerFilter(srv.id)}
                  className={`px-2.5 py-1 rounded-lg text-[11px] font-medium transition-colors shrink-0 flex items-center gap-1 ${
                    serverFilter === srv.id
                      ? 'bg-accent/15 text-accent border border-accent/30'
                      : 'bg-veron-control text-veron-muted hover:text-veron-text border border-transparent'
                  }`}
                >
                  <Server className="w-3 h-3" />
                  <span className="max-w-[110px] truncate">{srv.name}</span>
                </button>
              ))}
            </div>
          </div>

          {/* Config List */}
          <div className="flex-1 overflow-y-auto custom-scrollbar p-2 space-y-1">
            {filteredConfigs.length === 0 ? (
              <div className="px-3 py-8 text-center text-xs text-veron-muted">
                {configs.length === 0 ? t.configs.emptyList : t.configs.noMatches}
              </div>
            ) : (
              filteredConfigs.map((cfg) => {
                const isSelected = cfg.id === selectedId;
                const srvLabel = cfg.server_id
                  ? serverById.get(cfg.server_id)?.name ?? t.configs.unknownServer
                  : t.configs.localMachine;
                const isDeleting = confirmDeleteId === cfg.id;

                return (
                  <div
                    key={cfg.id}
                    onClick={() => handleSelectConfig(cfg.id)}
                    role="button"
                    tabIndex={0}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter' || e.key === ' ') {
                        e.preventDefault();
                        handleSelectConfig(cfg.id);
                      }
                    }}
                    className={`group rounded-xl p-2.5 border transition-all cursor-pointer ${
                      isSelected
                        ? 'bg-veron-card border-veron-borderHover shadow-card'
                        : 'bg-transparent border-transparent hover:bg-veron-control'
                    }`}
                  >
                    <div className="flex items-start justify-between gap-2">
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-1.5">
                          <span className="text-xs font-semibold text-veron-text truncate">
                            {cfg.name}
                          </span>
                          {cfg.is_secret && (
                            <Lock
                              className="w-3 h-3 text-veron-warning shrink-0"
                              aria-label={t.configs.secretBadge}
                            />
                          )}
                          {isSelected && isDirty && (
                            <span
                              className="w-1.5 h-1.5 rounded-full bg-accent shrink-0"
                              title={t.configs.unsavedBadge}
                            />
                          )}
                        </div>
                        <p className="text-[11px] font-mono text-veron-muted truncate mt-0.5">
                          {cfg.path}
                        </p>
                      </div>

                      {/* Edit / Delete actions */}
                      <div
                        className="flex items-center gap-0.5 opacity-0 group-hover:opacity-100 focus-within:opacity-100 transition-opacity shrink-0"
                        onClick={(e) => e.stopPropagation()}
                      >
                        <button
                          type="button"
                          onClick={() => openEditModal(cfg)}
                          title={t.configs.editEntry}
                          className="p-1 rounded-lg text-veron-muted hover:text-veron-text hover:bg-veron-controlHover transition-colors"
                        >
                          <Pencil className="w-3 h-3" />
                        </button>
                        {isDeleting ? (
                          <button
                            type="button"
                            onClick={() => handleDeleteEntry(cfg.id)}
                            title={t.configs.confirmRemove}
                            className="px-1.5 py-0.5 rounded-lg bg-veron-dangerSoft text-veron-danger text-[10px] font-medium"
                          >
                            {t.configs.removeBtn}
                          </button>
                        ) : (
                          <button
                            type="button"
                            onClick={() => setConfirmDeleteId(cfg.id)}
                            title={t.configs.removeEntry}
                            className="p-1 rounded-lg text-veron-muted hover:text-veron-danger hover:bg-veron-dangerSoft transition-colors"
                          >
                            <Trash2 className="w-3 h-3" />
                          </button>
                        )}
                      </div>
                    </div>

                    <div className="flex items-center gap-1.5 mt-2 flex-wrap">
                      <span className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded-md bg-veron-control text-[10px] text-veron-muted">
                        {cfg.server_id ? (
                          <Server className="w-2.5 h-2.5 text-accent" />
                        ) : (
                          <HardDrive className="w-2.5 h-2.5" />
                        )}
                        <span className="truncate max-w-[110px]">{srvLabel}</span>
                      </span>
                      {cfg.restart_service && (
                        <span className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded-md bg-veron-control text-[10px] font-mono text-veron-muted truncate max-w-[120px]">
                          <RotateCcw className="w-2.5 h-2.5" />
                          <span className="truncate">{cfg.restart_service}</span>
                        </span>
                      )}
                    </div>
                  </div>
                );
              })
            )}
          </div>
        </aside>

        {/* Main Editor Area */}
        <main className="flex-1 flex flex-col min-w-0 min-h-0 bg-veron-bg">
          {!selectedConfig ? (
            <div className="flex-1 flex items-center justify-center">
              <EmptyState
                icon={<FileCode2 className="w-7 h-7" />}
                title={t.configs.emptyTitle}
                description={t.configs.emptyDesc}
                action={
                  <button type="button" onClick={openCreateModal} className="v-btn-accent">
                    <Plus className="w-3.5 h-3.5" />
                    <span>{t.configs.addConfig}</span>
                  </button>
                }
              />
            </div>
          ) : (
            <>
              {/* Editor Top Toolbar */}
              <div className="flex flex-wrap items-center justify-between gap-2 px-4 py-2.5 border-b border-veron-border bg-veron-cardHeader shrink-0">
                <div className="flex items-center gap-2 min-w-0 flex-1">
                  <span className="text-xs font-semibold text-veron-text truncate">
                    {selectedConfig.name}
                  </span>
                  <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-lg bg-veron-control border border-veron-border text-[10px] text-veron-muted shrink-0">
                    {selectedConfig.server_id ? (
                      <Server className="w-3 h-3 text-accent" />
                    ) : (
                      <HardDrive className="w-3 h-3" />
                    )}
                    <span>{selectedServerName}</span>
                  </span>
                  <button
                    type="button"
                    onClick={handleCopyPath}
                    title={t.configs.copyPath}
                    className="hidden md:inline-flex items-center gap-1 px-2 py-0.5 rounded-lg bg-veron-control hover:bg-veron-controlHover text-[11px] font-mono text-veron-muted hover:text-veron-text transition-colors min-w-0 max-w-[320px]"
                  >
                    <span className="truncate">
                      {fileState?.resolved_path || selectedConfig.path}
                    </span>
                    {copiedPath ? (
                      <Check className="w-3 h-3 text-veron-success shrink-0" />
                    ) : (
                      <Copy className="w-3 h-3 shrink-0" />
                    )}
                  </button>
                  {fileState?.mode && (
                    <span className="hidden lg:inline-flex px-1.5 py-0.5 rounded-md bg-veron-control text-[10px] font-mono text-veron-muted shrink-0">
                      {fileState.mode}
                    </span>
                  )}
                  {fileState && (
                    <span className="hidden lg:inline-flex text-[10px] text-veron-faint shrink-0">
                      {fileState.exists ? formatBytes(fileState.size) : t.configs.newFileBadge}
                    </span>
                  )}
                  {isDirty && (
                    <span className="px-2 py-0.5 rounded-md bg-accent/15 text-accent text-[10px] font-semibold shrink-0">
                      {t.configs.unsavedBadge}
                    </span>
                  )}
                </div>

                {/* Editor Actions */}
                <div className="flex items-center gap-1.5 shrink-0 flex-wrap">
                  {selectedConfig.is_secret && fileState?.exists && (
                    <button
                      type="button"
                      onClick={() => setIsSecretRevealed((v) => !v)}
                      className="v-btn"
                      title={isSecretRevealed ? t.configs.hideSecret : t.configs.revealSecret}
                    >
                      {isSecretRevealed ? (
                        <EyeOff className="w-3.5 h-3.5" />
                      ) : (
                        <Eye className="w-3.5 h-3.5" />
                      )}
                      <span>
                        {isSecretRevealed ? t.configs.hideSecret : t.configs.revealSecret}
                      </span>
                    </button>
                  )}

                  <button
                    type="button"
                    onClick={() => setWordWrap((v) => !v)}
                    className={`v-btn ${wordWrap ? 'border-accent/40 text-accent' : ''}`}
                    title={t.configs.toggleWrap}
                  >
                    <WrapText className="w-3.5 h-3.5" />
                  </button>

                  <label
                    className="hidden xl:inline-flex items-center gap-1.5 px-2 py-1 rounded-lg bg-veron-control text-[11px] text-veron-muted cursor-pointer select-none"
                    title={t.configs.backupHint}
                  >
                    <input
                      type="checkbox"
                      checked={createBackup}
                      onChange={(e) => setCreateBackup(e.target.checked)}
                      className="accent-accent"
                    />
                    <span>.bak</span>
                  </label>

                  <button
                    type="button"
                    onClick={() => loadSelectedContent(selectedConfig.id)}
                    disabled={isLoadingContent}
                    className="v-btn"
                    title={t.configs.reloadFile}
                  >
                    <RefreshCw className={`w-3.5 h-3.5 ${isLoadingContent ? 'animate-spin' : ''}`} />
                  </button>

                  {selectedConfig.restart_service && (
                    <button
                      type="button"
                      onClick={() =>
                        isDirty ? handleSave({ restartAfter: true }) : handleRestartOnly()
                      }
                      disabled={isSaving || isRestarting || isMasked}
                      className="v-btn"
                      title={interpolate(t.configs.restartTooltip, {
                        service: selectedConfig.restart_service,
                      })}
                    >
                      <RotateCcw className={`w-3.5 h-3.5 ${isRestarting ? 'animate-spin' : ''}`} />
                      <span>
                        {isDirty ? t.configs.saveAndRestart : t.configs.restartService}
                      </span>
                    </button>
                  )}

                  <button
                    type="button"
                    onClick={() => handleSave()}
                    disabled={isSaving || isLoadingContent || isMasked || (!isDirty && Boolean(fileState?.exists))}
                    className="v-btn-accent"
                    title="Ctrl+S"
                  >
                    <Save className="w-3.5 h-3.5" />
                    <span>{isSaving ? t.configs.saving : t.configs.saveBtn}</span>
                  </button>
                </div>
              </div>

              {/* External Conflict Banner */}
              {conflictState && (
                <div className="flex flex-wrap items-center justify-between gap-2 px-4 py-2.5 bg-veron-dangerSoft border-b border-veron-danger/30 text-xs">
                  <div className="flex items-center gap-2 text-veron-danger">
                    <AlertTriangle className="w-4 h-4 shrink-0" />
                    <span>{conflictState.message}</span>
                  </div>
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={() => loadSelectedContent(selectedConfig.id)}
                      className="v-btn"
                    >
                      {t.configs.reloadFromServer}
                    </button>
                    <button
                      type="button"
                      onClick={() => handleSave({ force: true })}
                      className="v-btn-danger"
                    >
                      {t.configs.forceOverwrite}
                    </button>
                  </div>
                </div>
              )}

              {/* Editor Body */}
              <div className="flex-1 relative min-h-0 overflow-hidden bg-veron-card">
                {isLoadingContent ? (
                  <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 text-xs text-veron-muted">
                    <RefreshCw className="w-5 h-5 animate-spin text-accent" />
                    <span>{t.configs.loadingFile}</span>
                  </div>
                ) : contentError ? (
                  <div className="absolute inset-0 flex flex-col items-center justify-center gap-3 px-6 text-center">
                    <div className="w-12 h-12 rounded-2xl bg-veron-dangerSoft text-veron-danger flex items-center justify-center">
                      <AlertTriangle className="w-5 h-5" />
                    </div>
                    <p className="text-xs text-veron-danger max-w-md">{contentError}</p>
                    <button
                      type="button"
                      onClick={() => loadSelectedContent(selectedConfig.id)}
                      className="v-btn"
                    >
                      <RefreshCw className="w-3.5 h-3.5" />
                      <span>{t.configs.retry}</span>
                    </button>
                  </div>
                ) : isMasked ? (
                  <div className="absolute inset-0 flex flex-col items-center justify-center gap-3 px-6 text-center bg-veron-card">
                    <div className="w-14 h-14 rounded-2xl bg-veron-control border border-veron-border flex items-center justify-center text-veron-warning">
                      <Shield className="w-6 h-6" />
                    </div>
                    <div>
                      <h3 className="text-sm font-semibold text-veron-text">
                        {t.configs.secretMaskedTitle}
                      </h3>
                      <p className="text-xs text-veron-muted max-w-sm mt-1">
                        {t.configs.secretMaskedDesc}
                      </p>
                    </div>
                    <button
                      type="button"
                      onClick={() => setIsSecretRevealed(true)}
                      className="v-btn-accent"
                    >
                      <Eye className="w-3.5 h-3.5" />
                      <span>{t.configs.revealSecret}</span>
                    </button>
                  </div>
                ) : (
                  <ConfigCodeEditor
                    value={draftContent}
                    format={selectedConfig.format}
                    filePath={selectedConfig.path}
                    wordWrap={wordWrap}
                    fontSize={fontSize}
                    lineHeight={lineHeight}
                    onChange={setDraftContent}
                    onSave={() => handleSave()}
                  />
                )}
              </div>

              {/* Footer Status Strip */}
              <div className="flex items-center justify-between gap-3 px-4 py-1.5 border-t border-veron-borderSubtle bg-veron-sidebar text-[11px] text-veron-muted shrink-0">
                <div className="flex items-center gap-3 min-w-0">
                  <span className="truncate">
                    {selectedConfig.description || selectedConfig.path}
                  </span>
                </div>
                <div className="flex items-center gap-3 shrink-0 font-mono text-[10px]">
                  <span>{selectedConfig.format.toUpperCase()}</span>
                  <span>UTF-8</span>
                  {selectedConfig.is_secret && (
                    <span className="text-veron-warning">0600 · SECRET</span>
                  )}
                  <span>Ctrl+S · Ctrl+F</span>
                </div>
              </div>
            </>
          )}
        </main>
      </div>

      {/* Add / Edit Named Config Modal */}
      {isFormOpen && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-veron-overlay p-4 animate-overlay-in"
          onClick={() => setIsFormOpen(false)}
        >
          <div
            className="w-full max-w-lg rounded-2xl bg-veron-elevated border border-veron-borderStrong shadow-pop overflow-hidden animate-dialog-in"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between px-5 py-3.5 border-b border-veron-border bg-veron-cardHeader">
              <div className="flex items-center gap-2">
                <FileCode2 className="w-4 h-4 text-accent" />
                <h2 className="text-sm font-semibold text-veron-text">
                  {formState.id ? t.configs.editModalTitle : t.configs.addModalTitle}
                </h2>
              </div>
              <button
                type="button"
                onClick={() => setIsFormOpen(false)}
                className="p-1 rounded-lg text-veron-muted hover:text-veron-text hover:bg-veron-control transition-colors"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <form onSubmit={handleSubmitForm} className="p-5 space-y-4">
              {formError && (
                <div className="p-2.5 rounded-xl bg-veron-dangerSoft border border-veron-danger/30 text-xs text-veron-danger">
                  {formError}
                </div>
              )}

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                <div>
                  <label className="block text-[11px] font-medium text-veron-muted mb-1">
                    {t.configs.fieldName}
                  </label>
                  <input
                    type="text"
                    value={formState.name}
                    onChange={(e) => setFormState((s) => ({ ...s, name: e.target.value }))}
                    placeholder="altconfig"
                    className="v-input w-full"
                    autoFocus
                  />
                </div>

                <div>
                  <label className="block text-[11px] font-medium text-veron-muted mb-1">
                    {t.configs.fieldServer}
                  </label>
                  <select
                    value={formState.server_id}
                    onChange={(e) => setFormState((s) => ({ ...s, server_id: e.target.value }))}
                    className="v-input w-full"
                  >
                    <option value="">{t.configs.localMachine}</option>
                    {servers.map((srv) => (
                      <option key={srv.id} value={srv.id}>
                        {srv.name} ({srv.user}@{srv.host})
                      </option>
                    ))}
                  </select>
                </div>
              </div>

              <div>
                <label className="block text-[11px] font-medium text-veron-muted mb-1">
                  {t.configs.fieldPath}
                </label>
                <input
                  type="text"
                  value={formState.path}
                  onChange={(e) => setFormState((s) => ({ ...s, path: e.target.value }))}
                  placeholder="~/.config/app/config.toml"
                  className="v-input w-full font-mono"
                />
                <p className="text-[10px] text-veron-faint mt-1">{t.configs.fieldPathHint}</p>
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                <div>
                  <label className="block text-[11px] font-medium text-veron-muted mb-1">
                    {t.configs.fieldFormat}
                  </label>
                  <select
                    value={formState.format}
                    onChange={(e) =>
                      setFormState((s) => ({ ...s, format: e.target.value as ConfigFormat }))
                    }
                    className="v-input w-full"
                  >
                    {FORMAT_OPTIONS.map((opt) => (
                      <option key={opt.value} value={opt.value}>
                        {opt.label}
                      </option>
                    ))}
                  </select>
                </div>

                <div>
                  <label className="block text-[11px] font-medium text-veron-muted mb-1">
                    {t.configs.fieldService}
                  </label>
                  <input
                    type="text"
                    value={formState.restart_service}
                    onChange={(e) =>
                      setFormState((s) => ({ ...s, restart_service: e.target.value }))
                    }
                    placeholder="my-service.service"
                    className="v-input w-full font-mono"
                  />
                </div>
              </div>

              <div>
                <label className="block text-[11px] font-medium text-veron-muted mb-1">
                  {t.configs.fieldDescription}
                </label>
                <input
                  type="text"
                  value={formState.description}
                  onChange={(e) => setFormState((s) => ({ ...s, description: e.target.value }))}
                  placeholder={t.configs.fieldDescriptionPlaceholder}
                  className="v-input w-full"
                />
              </div>

              <div className="space-y-2 pt-1">
                <label className="flex items-start gap-2.5 cursor-pointer select-none">
                  <input
                    type="checkbox"
                    checked={formState.is_secret}
                    onChange={(e) => setFormState((s) => ({ ...s, is_secret: e.target.checked }))}
                    className="mt-0.5 accent-accent"
                  />
                  <div>
                    <span className="text-xs font-medium text-veron-text">
                      {t.configs.fieldSecret}
                    </span>
                    <p className="text-[11px] text-veron-muted">{t.configs.fieldSecretHint}</p>
                  </div>
                </label>

                {formState.restart_service.trim() && (
                  <label className="flex items-center gap-2.5 cursor-pointer select-none">
                    <input
                      type="checkbox"
                      checked={formState.restart_user_unit}
                      onChange={(e) =>
                        setFormState((s) => ({ ...s, restart_user_unit: e.target.checked }))
                      }
                      className="accent-accent"
                    />
                    <span className="text-xs text-veron-muted">{t.configs.fieldUserUnit}</span>
                  </label>
                )}
              </div>

              <div className="flex items-center justify-end gap-2 pt-2 border-t border-veron-borderSubtle">
                <button
                  type="button"
                  onClick={() => setIsFormOpen(false)}
                  className="v-btn"
                >
                  {t.configs.cancelBtn}
                </button>
                <button
                  type="submit"
                  disabled={isSubmittingForm}
                  className="v-btn-accent"
                >
                  {isSubmittingForm ? t.configs.saving : t.configs.saveEntryBtn}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}
    </div>
  );
};
