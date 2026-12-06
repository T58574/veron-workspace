import React, { useState, useEffect, useMemo, useCallback } from 'react';
import {
  FolderOpen,
  Trash2,
  RefreshCw,
  Copy,
  Check,
  Image as ImageIcon,
  LayoutGrid,
  Grid3x3,
  List,
  CloudDownload,
  CloudOff,
  AlertCircle,
} from 'lucide-react';
import {
  fetchCapturesList,
  deleteCaptureFile,
  clearCaptures,
  openCapturesFolder,
  copyToGlobalClipboard,
  syncServerCaptures,
  clearServerCaptures,
  CaptureItem,
} from '../services/api';
import { CapturesInfo } from '../types';
import { useServers } from '../hooks/useServers';
import { loadServers } from '../services/serverRegistry';
import { PREFERENCE_KEYS, readString, writeString } from '../services/preferences';
import { CapturePreviewModal } from './CapturePreviewModal';
import { PageHeader } from './ui/PageHeader';
import { EmptyState } from './ui/EmptyState';
import { BackButton } from './ui/BackButton';
import { SearchField } from './ui/SearchField';
import { useI18n } from '../i18n';

type ViewMode = 'grid' | 'compact' | 'list';

interface CapturesGalleryViewProps {
  onBackToTerminal?: () => void;
  capturesInfo?: CapturesInfo | null;
  onRefreshCapturesInfo?: () => void;
  onToast?: (message: string) => void;
}

const formatBytes = (b: number) =>
  b === 0 ? '0 B' : b < 1048576 ? `${(b / 1024).toFixed(1)} KB` : `${(b / 1048576).toFixed(1)} MB`;

const formatDate = (ts: number) =>
  ts ? new Date(ts > 1e11 ? ts : ts * 1000).toLocaleString(undefined, { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' }) : '—';

export const CapturesGalleryView: React.FC<CapturesGalleryViewProps> = ({
  onBackToTerminal, capturesInfo, onRefreshCapturesInfo, onToast,
}) => {
  const { t, interpolate } = useI18n();
  const [items, setItems] = useState<CaptureItem[]>([]);
  const [isLoading, setIsLoading] = useState(false);
  const [searchQuery, setSearchQuery] = useState('');
  const [previewItem, setPreviewItem] = useState<CaptureItem | null>(null);
  const [copiedPath, setCopiedPath] = useState<string | null>(null);
  const [isConfirmingClear, setIsConfirmingClear] = useState(false);
  const servers = useServers();
  const [isSyncing, setIsSyncing] = useState(false);
  const [isClearingVps, setIsClearingVps] = useState(false);
  const [isConfirmingVpsClear, setIsConfirmingVpsClear] = useState(false);
  const [failedImages, setFailedImages] = useState<Record<string, boolean>>({});
  const [viewMode, setViewMode] = useState<ViewMode>(() => {
    return (readString(PREFERENCE_KEYS.capturesViewMode) as ViewMode) || 'grid';
  });

  useEffect(() => {
    loadServers().catch(() => {});
  }, []);

  const handleSetViewMode = (mode: ViewMode) => {
    setViewMode(mode);
    writeString(PREFERENCE_KEYS.capturesViewMode, mode);
  };

  const handleSyncWithServers = async () => {
    if (servers.length === 0 || isSyncing) return;
    setIsSyncing(true);
    onToast?.(t.captures.syncWithVps);
    let totalNew = 0;
    try {
      for (const server of servers) {
        try {
          const res = await syncServerCaptures(server.id);
          totalNew += res.synced_count;
        } catch (err) {
          console.warn(`Sync failed for ${server.name}:`, err);
        }
      }
      await loadCaptures();
      if (totalNew > 0) {
        onToast?.(interpolate(t.captures.syncedNew, { count: totalNew }));
      } else {
        onToast?.(t.captures.syncUpToDate);
      }
    } catch {
      onToast?.(t.captures.syncFailed);
    } finally {
      setIsSyncing(false);
    }
  };

  const handleClearVpsCaptures = async () => {
    if (!isConfirmingVpsClear) {
      setIsConfirmingVpsClear(true);
      setTimeout(() => setIsConfirmingVpsClear(false), 4000);
      return;
    }
    if (servers.length === 0 || isClearingVps) return;
    setIsClearingVps(true);
    setIsConfirmingVpsClear(false);
    onToast?.(t.captures.clearVps);
    let totalDeleted = 0;
    let totalBytes = 0;
    try {
      for (const server of servers) {
        try {
          const res = await clearServerCaptures(server.id);
          totalDeleted += res.deleted_count;
          totalBytes += res.freed_bytes;
        } catch (err) {
          console.warn(`Clear captures failed for ${server.name}:`, err);
        }
      }
      if (totalDeleted > 0) {
        onToast?.(interpolate(t.captures.vpsDeleted, { count: totalDeleted, size: formatBytes(totalBytes) }));
      } else {
        onToast?.(t.captures.vpsNothingToDelete);
      }
    } catch {
      onToast?.(t.captures.vpsClearFailed);
    } finally {
      setIsClearingVps(false);
    }
  };

  const loadCaptures = useCallback(async () => {
    setIsLoading(true);
    try {
      const data = await fetchCapturesList();
      setItems(data);
      onRefreshCapturesInfo?.();
    } catch (e) {
      console.error('Failed to load captures:', e);
      onToast?.(t.captures.loadFailed);
    } finally {
      setIsLoading(false);
    }
  }, [onRefreshCapturesInfo, onToast, t.captures.loadFailed]);

  useEffect(() => {
    loadCaptures();
  }, [loadCaptures]);

  const filteredItems = useMemo(() =>
    searchQuery.trim() ? items.filter((i) => i.filename.toLowerCase().includes(searchQuery.toLowerCase().trim())) : items,
    [items, searchQuery]
  );

  const totalSizeFormatted = useMemo(() =>
    capturesInfo?.size_formatted || formatBytes(items.reduce((s, i) => s + i.size_bytes, 0)),
    [capturesInfo, items]
  );

  const handleCopyPath = async (e: React.MouseEvent, path: string) => {
    e.stopPropagation();
    await copyToGlobalClipboard(path);
    setCopiedPath(path);
    onToast?.(t.captures.pathCopied);
    setTimeout(() => setCopiedPath(null), 1500);
  };

  const handleDelete = async (e: React.MouseEvent, filename: string) => {
    e.stopPropagation();
    try {
      await deleteCaptureFile(filename);
      setItems((prev) => prev.filter((i) => i.filename !== filename));
      onRefreshCapturesInfo?.();
      onToast?.(interpolate(t.captures.fileDeleted, { name: filename }));
      // Clean up from VPS servers so it doesn't get re-synced
      if (servers.length > 0) {
        for (const server of servers) {
          clearServerCaptures(server.id, filename).catch(() => {});
        }
      }
    } catch {
      onToast?.(t.captures.deleteFailed);
    }
  };

  const handleClearAll = async () => {
    if (!isConfirmingClear) { setIsConfirmingClear(true); return; }
    try {
      const count = await clearCaptures();
      let vpsDeleted = 0;
      if (servers.length > 0) {
        for (const server of servers) {
          try {
            const res = await clearServerCaptures(server.id);
            vpsDeleted += res.deleted_count;
          } catch {}
        }
      }
      setItems([]);
      setIsConfirmingClear(false);
      onRefreshCapturesInfo?.();
      if (vpsDeleted > 0) {
        onToast?.(interpolate(t.captures.clearedLocalAndVps, { count, vps: vpsDeleted }));
      } else {
        onToast?.(interpolate(t.captures.clearedAll, { count }));
      }
    } catch {
      onToast?.(t.captures.clearFailed);
    }
  };

  const viewModeButton = (mode: ViewMode, icon: React.ReactNode, title: string) => (
    <button
      type="button"
      onClick={() => handleSetViewMode(mode)}
      aria-pressed={viewMode === mode}
      title={title}
      className={`p-1.5 rounded-lg transition-colors press-scale ${
        viewMode === mode ? 'bg-veron-controlHover text-veron-text shadow-sm' : 'text-veron-muted hover:text-veron-text'
      }`}
    >
      {icon}
    </button>
  );

  return (
    <div className="flex-1 flex flex-col h-full w-full bg-veron-bg text-veron-text select-none overflow-hidden animate-fade-in">
      <PageHeader
        icon={<ImageIcon className="w-4 h-4" />}
        title={t.captures.title}
        subtitle={t.captures.subtitle}
        badge={
          <span className="v-chip font-mono">
            {items.length} · {totalSizeFormatted}
          </span>
        }
        leading={onBackToTerminal && <BackButton onClick={onBackToTerminal} label={t.captures.back} showHint={false} />}
        actions={
          <>
            {/* View mode switcher */}
            <div className="flex items-center p-0.5 rounded-xl bg-veron-card border border-veron-border">
              {viewModeButton('grid', <LayoutGrid className="w-3.5 h-3.5" />, t.captures.viewGrid)}
              {viewModeButton('compact', <Grid3x3 className="w-3.5 h-3.5" />, t.captures.viewCompact)}
              {viewModeButton('list', <List className="w-3.5 h-3.5" />, t.captures.viewList)}
            </div>

            {/* Quick Search */}
            <SearchField
              value={searchQuery}
              onChange={setSearchQuery}
              placeholder={t.captures.searchPlaceholder}
              className="w-40 sm:w-52"
            />

            {/* Sync with VPS */}
            {servers.length > 0 && (
              <button
                type="button"
                onClick={handleSyncWithServers}
                disabled={isSyncing}
                className="v-btn"
                title={t.captures.syncTip}
              >
                <CloudDownload className={`w-3.5 h-3.5 text-accent ${isSyncing ? 'animate-bounce' : ''}`} />
                <span className="hidden md:inline">{isSyncing ? t.captures.syncing : t.captures.syncWithVps}</span>
              </button>
            )}

            {/* Clear VPS Captures */}
            {servers.length > 0 && (
              <button
                type="button"
                onClick={handleClearVpsCaptures}
                disabled={isClearingVps || isSyncing}
                className={isConfirmingVpsClear ? 'v-btn-danger animate-pulse' : 'v-btn-danger-ghost'}
                title={t.captures.clearVpsTip}
              >
                <CloudOff className={`w-3.5 h-3.5 ${isClearingVps ? 'animate-spin' : ''}`} />
                <span className="hidden md:inline">
                  {isClearingVps
                    ? t.captures.clearingVps
                    : isConfirmingVpsClear
                    ? t.captures.clearVpsConfirm
                    : t.captures.clearVps}
                </span>
              </button>
            )}

            {/* Refresh */}
            <button
              type="button"
              onClick={loadCaptures}
              disabled={isLoading}
              className="v-icon-btn"
              title={t.captures.refresh}
            >
              <RefreshCw className={`w-3.5 h-3.5 ${isLoading ? 'animate-spin text-accent' : ''}`} />
            </button>

            {/* Open captures folder */}
            <button
              type="button"
              onClick={openCapturesFolder}
              className="v-btn"
              title={t.captures.openFolderTip}
            >
              <FolderOpen className="w-3.5 h-3.5 text-accent" />
              <span className="hidden md:inline">{t.captures.openFolder}</span>
            </button>

            {/* Clear all */}
            {items.length > 0 && (
              <button
                type="button"
                onClick={handleClearAll}
                className={isConfirmingClear ? 'v-btn-danger animate-pulse' : 'v-btn-danger-ghost'}
                title={t.captures.clearAllTip}
              >
                <Trash2 className="w-3.5 h-3.5" />
                <span className="hidden md:inline">
                  {isConfirmingClear ? t.captures.clearAllConfirm : t.captures.clearAll}
                </span>
              </button>
            )}
          </>
        }
      />

      {/* Main Gallery Area */}
      <div className="flex-1 overflow-y-auto p-5 min-h-0 custom-scrollbar">
        {filteredItems.length === 0 ? (
          <EmptyState
            className="h-full min-h-[300px]"
            icon={<ImageIcon className="w-8 h-8 stroke-1" />}
            title={searchQuery ? t.captures.notFoundTitle : t.captures.emptyTitle}
            description={
              searchQuery
                ? interpolate(t.captures.notFoundDesc, { query: searchQuery })
                : t.captures.emptyDesc
            }
          />
        ) : viewMode === 'list' ? (
          /* List View */
          <div className="flex flex-col divide-y divide-veron-borderSubtle border border-veron-border rounded-2xl overflow-hidden bg-veron-card">
            {filteredItems.map((item) => (
              <div
                key={item.filename}
                onClick={() => setPreviewItem(item)}
                className="group flex items-center justify-between p-3 hover:bg-veron-elevated transition-colors cursor-pointer"
              >
                <div className="flex items-center gap-3 min-w-0 pr-3">
                  <div className="w-12 h-12 rounded-xl bg-veron-bg border border-veron-border overflow-hidden shrink-0 flex items-center justify-center">
                    {failedImages[item.filename] ? (
                      <AlertCircle className="w-4 h-4 text-veron-warning" />
                    ) : (
                      <img
                        src={item.url}
                        alt={item.filename}
                        loading="lazy"
                        onError={() => setFailedImages((prev) => ({ ...prev, [item.filename]: true }))}
                        className="w-full h-full object-cover"
                      />
                    )}
                  </div>
                  <div className="flex flex-col min-w-0">
                    <span className="text-xs font-mono font-medium text-veron-text truncate" title={item.filename}>
                      {item.filename}
                    </span>
                    <span className="text-[11px] text-veron-muted truncate select-all font-mono" title={item.file_path}>
                      {item.file_path}
                    </span>
                  </div>
                </div>

                <div className="flex items-center gap-4 shrink-0">
                  <div className="flex flex-col items-end text-[10px] text-veron-muted font-mono hidden sm:flex">
                    <span>{formatDate(item.modified_ts)}</span>
                    <span>{formatBytes(item.size_bytes)}</span>
                  </div>
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      onClick={(e) => handleCopyPath(e, item.file_path)}
                      className="p-1.5 rounded-lg hover:bg-veron-control text-veron-muted hover:text-veron-text transition-colors press-scale"
                      title={t.captures.copyPath}
                    >
                      {copiedPath === item.file_path ? (
                        <Check className="w-3.5 h-3.5 text-veron-success" />
                      ) : (
                        <Copy className="w-3.5 h-3.5" />
                      )}
                    </button>
                    <button
                      type="button"
                      onClick={(e) => handleDelete(e, item.filename)}
                      className="p-1.5 rounded-lg hover:bg-veron-dangerSoft text-veron-muted hover:text-veron-danger transition-colors press-scale"
                      title={t.captures.delete}
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>
              </div>
            ))}
          </div>
        ) : (
          /* Grid & Compact Views */
          <div
            className={`grid gap-3.5 ${
              viewMode === 'compact'
                ? 'grid-cols-3 sm:grid-cols-4 md:grid-cols-6 lg:grid-cols-8 gap-2.5'
                : 'grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5'
            }`}
          >
            {filteredItems.map((item) => (
              <div
                key={item.filename}
                onClick={() => setPreviewItem(item)}
                className="group relative flex flex-col bg-veron-card hover:bg-veron-elevated border border-veron-border hover:border-accent/40 rounded-2xl overflow-hidden shadow-card hover:shadow-panel transition-all cursor-pointer"
              >
                {/* Image Aspect Box */}
                <div
                  className={`relative w-full bg-veron-bg overflow-hidden flex items-center justify-center ${
                    viewMode === 'compact' ? 'aspect-square' : 'aspect-video'
                  }`}
                >
                  {failedImages[item.filename] ? (
                    <div className="flex flex-col items-center justify-center p-2 text-center text-veron-muted">
                      <AlertCircle className="w-5 h-5 text-veron-warning mb-1" />
                      <span className="text-[10px]">{t.captures.imageLoadFailed}</span>
                    </div>
                  ) : (
                    <img
                      src={item.url}
                      alt={item.filename}
                      loading="lazy"
                      onError={() => setFailedImages((prev) => ({ ...prev, [item.filename]: true }))}
                      className="w-full h-full object-cover transition-transform duration-300 group-hover:scale-105"
                    />
                  )}

                  {/* Hover Overlay Actions */}
                  <div className="absolute inset-0 bg-veron-overlay opacity-0 group-hover:opacity-100 transition-opacity flex items-center justify-center gap-2 p-2">
                    <button
                      type="button"
                      onClick={(e) => handleCopyPath(e, item.file_path)}
                      className="p-2 rounded-xl bg-veron-controlHover hover:bg-veron-controlHover text-veron-text transition-transform press-scale"
                      title={t.captures.copyPath}
                    >
                      {copiedPath === item.file_path ? (
                        <Check className="w-3.5 h-3.5 text-veron-success" />
                      ) : (
                        <Copy className="w-3.5 h-3.5" />
                      )}
                    </button>

                    <button
                      type="button"
                      onClick={(e) => handleDelete(e, item.filename)}
                      className="p-2 rounded-xl bg-veron-dangerSoft hover:bg-veron-danger/25 text-veron-danger transition-transform press-scale"
                      title={t.captures.delete}
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>

                {/* Metadata details */}
                <div className={`p-2.5 flex flex-col gap-0.5 ${viewMode === 'compact' ? 'p-1.5' : ''}`}>
                  <span className="text-xs font-mono font-medium text-veron-text truncate" title={item.filename}>
                    {item.filename}
                  </span>
                  <div className="flex items-center justify-between text-[10px] text-veron-muted">
                    <span>{formatDate(item.modified_ts)}</span>
                    <span className="font-mono">{formatBytes(item.size_bytes)}</span>
                  </div>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Full-size preview modal */}
      {previewItem && (
        <CapturePreviewModal
          item={previewItem}
          onClose={() => setPreviewItem(null)}
          onCopyPath={(p) => { copyToGlobalClipboard(p); onToast?.(t.captures.pathCopied); }}
          onDelete={(f) => {
            deleteCaptureFile(f);
            setItems((prev) => prev.filter((i) => i.filename !== f));
            onRefreshCapturesInfo?.();
            onToast?.(interpolate(t.captures.fileDeleted, { name: f }));
          }}
        />
      )}
    </div>
  );
};
