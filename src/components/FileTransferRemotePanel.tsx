import React, { useState } from 'react';
import {
  Download,
  FolderArchive,
  FileText,
  Folder,
  FolderPlus,
  Trash2,
  X,
  Loader2,
  RefreshCw,
  CornerLeftUp,
  User as UserIcon,
  HardDrive,
  Terminal,
} from 'lucide-react';
import { RemoteServer } from '../types';
import { getServerFsDownloadUrl } from '../services/api';
import { useI18n } from '../i18n';
import { formatFileSize } from '../utils/sessionUtils';

export interface ServerFileItem {
  name: string;
  is_dir: boolean;
  size: number;
  modified_ms: number;
}

export interface FileTransferRemotePanelProps {
  servers: RemoteServer[];
  selectedServerId: string;
  serverCurrentPath: string;
  serverFiles: ServerFileItem[];
  isLoadingServer: boolean;
  serverError: string | null;
  pathInput: string;
  setPathInput: (path: string) => void;
  onSelectServer: (srvId: string) => void;
  onGoUp: () => void;
  onApplyManualPath: () => void;
  onOpenFolder: (folderName: string) => void;
  onCreateFolder: (name: string) => void;
  onDeleteServerItem: (itemName: string) => void;
  onRefresh: () => void;
  onCdInTerminal?: () => void;
  onClearError: () => void;
}

export const FileTransferRemotePanel: React.FC<FileTransferRemotePanelProps> = ({
  servers,
  selectedServerId,
  serverCurrentPath,
  serverFiles,
  isLoadingServer,
  serverError,
  pathInput,
  setPathInput,
  onSelectServer,
  onGoUp,
  onApplyManualPath,
  onOpenFolder,
  onCreateFolder,
  onDeleteServerItem,
  onRefresh,
  onCdInTerminal,
  onClearError,
}) => {
  const { t } = useI18n();
  const [isCreatingFolder, setIsCreatingFolder] = useState<boolean>(false);
  const [newFolderName, setNewFolderName] = useState<string>('');

  const handleCreateFolder = () => {
    const trimmed = newFolderName.trim();
    if (!trimmed) return;
    onCreateFolder(trimmed);
    setNewFolderName('');
    setIsCreatingFolder(false);
  };

  return (
    <div className="flex flex-col h-full min-h-0 bg-veron-bg/60 p-4 space-y-3 overflow-hidden">
      {/* Header: Title & Dynamic Server / User Selector from Veron */}
      <div className="flex flex-wrap items-center justify-between gap-2 shrink-0">
        <div className="flex items-center gap-2">
          <HardDrive className="w-4 h-4 text-accent" />
          <span className="text-xs font-bold text-veron-text uppercase tracking-wider">
            {t.transfer.serverSide}
          </span>
        </div>

        {/* Dynamic User Selector from Veron Data */}
        {servers.length > 0 && (
          <div className="flex items-center gap-1.5">
            <UserIcon className="w-3.5 h-3.5 text-accent" />
            <span className="text-xs font-semibold text-veron-muted">
              {t.transfer.targetUser}
            </span>
            <select
              value={selectedServerId}
              onChange={(e) => onSelectServer(e.target.value)}
              className="px-2.5 py-1 rounded-xl bg-veron-card border border-veron-border text-xs text-veron-text font-bold focus:outline-none focus:border-accent"
            >
              {servers.map((s) => (
                <option key={s.id} value={s.id}>
                  {s.name} ({s.user})
                </option>
              ))}
              <option value="local">Local System</option>
            </select>
          </div>
        )}

        {/* Quick Actions */}
        <div className="flex items-center gap-1.5">
          {onCdInTerminal && (
            <button
              type="button"
              onClick={onCdInTerminal}
              title={t.transfer.openInTerminal}
              className="px-2 py-1 rounded bg-accent/15 hover:bg-accent/25 text-accent text-[11px] font-semibold flex items-center gap-1 transition-colors"
            >
              <Terminal className="w-3 h-3" />
              <span className="hidden sm:inline">cd in terminal</span>
            </button>
          )}

          <button
            type="button"
            onClick={() => setIsCreatingFolder(true)}
            title={t.transfer.newFolder}
            className="px-2 py-1 rounded bg-veron-elevated hover:bg-veron-hover border border-veron-border text-accent text-[11px] font-semibold flex items-center gap-1 transition-colors press-scale"
          >
            <FolderPlus className="w-3.5 h-3.5" />
            <span>{t.transfer.newFolder}</span>
          </button>

          <button
            type="button"
            onClick={() => {
              window.open(
                getServerFsDownloadUrl(
                  serverCurrentPath,
                  selectedServerId === 'local' ? undefined : selectedServerId
                ),
                '_blank'
              );
            }}
            title={t.transfer.downloadZip}
            className="p-1.5 rounded-lg bg-veron-elevated hover:bg-veron-hover border border-veron-border text-veron-text hover:text-accent transition-colors"
          >
            <Download className="w-3.5 h-3.5" />
          </button>

          <button
            type="button"
            onClick={onRefresh}
            title="Refresh"
            className="p-1.5 rounded-lg text-veron-muted hover:text-veron-text transition-colors"
          >
            <RefreshCw
              className={`w-3.5 h-3.5 ${isLoadingServer ? 'animate-spin' : ''}`}
            />
          </button>
        </div>
      </div>

      {/* Address Bar Navigation */}
      <div className="flex items-center gap-1.5 p-1.5 rounded-xl bg-veron-elevated border border-veron-border shrink-0">
        <button
          type="button"
          onClick={onGoUp}
          disabled={serverCurrentPath === '/' || serverCurrentPath === ''}
          title={t.transfer.upFolder}
          className={`p-1.5 rounded-lg transition-colors ${
            serverCurrentPath !== '/' && serverCurrentPath !== ''
              ? 'hover:bg-veron-hover text-veron-text'
              : 'text-veron-muted/40 cursor-not-allowed'
          }`}
        >
          <CornerLeftUp className="w-3.5 h-3.5" />
        </button>

        <div className="flex-1 flex items-center min-w-0 px-2 py-0.5 bg-veron-bg rounded-xl border border-veron-borderSubtle gap-1.5">
          <input
            type="text"
            value={pathInput}
            onChange={(e) => setPathInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') onApplyManualPath();
            }}
            placeholder={t.transfer.manualPathPlaceholder}
            className="flex-1 bg-transparent text-[11px] text-veron-text font-mono outline-none"
          />
          <button
            type="button"
            onClick={onApplyManualPath}
            className="text-[10px] px-2 py-0.5 rounded bg-accent/15 hover:bg-accent/25 text-accent font-semibold transition-colors"
          >
            {t.transfer.goPath}
          </button>
        </div>
      </div>

      {/* Inline Create Folder Form */}
      {isCreatingFolder && (
        <div className="p-2.5 rounded-xl bg-veron-card border border-accent/40 shadow-sm flex items-center gap-2 shrink-0 animate-dropdown-in">
          <FolderPlus className="w-4 h-4 text-accent shrink-0" />
          <span className="text-[11px] text-veron-muted select-none truncate max-w-[200px]">
            {serverCurrentPath}/
          </span>
          <input
            type="text"
            value={newFolderName}
            onChange={(e) => setNewFolderName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') handleCreateFolder();
              if (e.key === 'Escape') setIsCreatingFolder(false);
            }}
            autoFocus
            placeholder={t.transfer.newFolderPlaceholder}
            className="flex-1 px-2 py-1 rounded bg-veron-elevated border border-veron-border text-xs text-veron-text outline-none focus:border-accent font-mono"
          />
          <button
            type="button"
            onClick={handleCreateFolder}
            className="px-2.5 py-1 rounded bg-accent text-accent-fg text-xs font-semibold press-scale"
          >
            {t.transfer.create}
          </button>
          <button
            type="button"
            onClick={() => setIsCreatingFolder(false)}
            className="p-1 rounded text-veron-muted hover:text-veron-text"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      )}

      {serverError && (
        <div className="p-2 rounded-lg bg-veron-dangerSoft border border-veron-danger/30 text-veron-danger text-xs shrink-0 flex items-center justify-between">
          <span>{serverError}</span>
          <button
            onClick={onClearError}
            className="p-0.5 hover:opacity-80"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      )}

      {/* Server Directory Contents List */}
      <div className="flex-1 border border-veron-border rounded-xl bg-veron-elevated/70 overflow-hidden flex flex-col min-h-0">
        <div className="px-3 py-1.5 border-b border-veron-border bg-veron-cardHeader flex items-center justify-between text-[11px] text-veron-muted font-medium shrink-0">
          <span className="font-mono truncate max-w-[280px]">
            {serverCurrentPath}
          </span>
          <span>{serverFiles.length} items</span>
        </div>

        <div className="flex-1 overflow-y-auto divide-y divide-veron-borderSubtle custom-scrollbar">
          {isLoadingServer ? (
            <div className="h-full flex items-center justify-center gap-2 text-xs text-veron-muted">
              <Loader2 className="w-4 h-4 animate-spin text-accent" />
              <span>Loading directory contents...</span>
            </div>
          ) : serverFiles.length === 0 ? (
            <div className="h-full flex items-center justify-center text-xs text-veron-muted">
              {t.transfer.folderEmpty}
            </div>
          ) : (
            serverFiles.map((item) => (
              <div
                key={item.name}
                onDoubleClick={() => item.is_dir && onOpenFolder(item.name)}
                className="flex items-center justify-between px-3 py-2 text-xs hover:bg-veron-hover transition-colors group cursor-pointer"
              >
                <div className="flex items-center gap-2.5 min-w-0">
                  {item.is_dir ? (
                    <Folder className="w-4 h-4 text-accent shrink-0" />
                  ) : item.name.endsWith('.zip') || item.name.endsWith('.tar.gz') ? (
                    <FolderArchive className="w-4 h-4 text-veron-warning shrink-0" />
                  ) : (
                    <FileText className="w-4 h-4 text-veron-muted shrink-0" />
                  )}

                  <span
                    onClick={() => item.is_dir && onOpenFolder(item.name)}
                    className={`font-mono truncate select-none ${
                      item.is_dir
                        ? 'text-accent font-semibold hover:underline'
                        : 'text-veron-text'
                    }`}
                  >
                    {item.name}
                  </span>
                </div>

                {/* Right metadata & Hover action icons */}
                <div className="flex items-center gap-2 shrink-0 ml-3">
                  <span className="text-[11px] text-veron-muted font-mono">
                    {item.is_dir ? 'folder' : formatFileSize(item.size)}
                  </span>

                  <div className="flex items-center gap-1 opacity-0 group-hover:opacity-100 transition-opacity">
                    {/* Download individual item */}
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        const targetItemPath = `${serverCurrentPath.replace(/\/+$/, '')}/${item.name}`;
                        window.open(
                          getServerFsDownloadUrl(
                            targetItemPath,
                            selectedServerId === 'local' ? undefined : selectedServerId
                          ),
                          '_blank'
                        );
                      }}
                      title={t.transfer.downloadItem}
                      className="p-1 rounded text-veron-muted hover:text-accent hover:bg-veron-hover transition-colors"
                    >
                      <Download className="w-3.5 h-3.5" />
                    </button>

                    {/* Delete item on server */}
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        onDeleteServerItem(item.name);
                      }}
                      title={t.transfer.deleteItem}
                      className="p-1 rounded text-veron-muted hover:text-veron-danger hover:bg-veron-dangerSoft transition-colors"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  );
};
