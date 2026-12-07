import React, { useState, useEffect, useCallback } from 'react';
import {
  X,
  Check,
  AlertCircle,
  FolderSync,
} from 'lucide-react';
import { Workspace } from '../types';
import {
  listServerFs,
  uploadServerFs,
  createServerFsFolder,
  deleteServerFsItem,
} from '../services/api';
import { useI18n } from '../i18n';
import { FileTransferLocalPanel } from './FileTransferLocalPanel';
import { FileTransferRemotePanel, ServerFileItem } from './FileTransferRemotePanel';
import { useLatest } from '../hooks/useLatest';
import { useServers } from '../hooks/useServers';
import { loadServers } from '../services/serverRegistry';

interface FileTransferModalProps {
  isOpen: boolean;
  onClose: () => void;
  workspaces?: Workspace[];
  activeWorkspaceId?: string;
  onRunTerminalCommand?: (cmd: string) => void;
}

export interface LocalFileItem {
  id: string;
  file: File;
  name: string;
  relativePath: string;
  size: number;
  isArchive: boolean;
}

export const FileTransferModal: React.FC<FileTransferModalProps> = ({
  isOpen,
  onClose,
  workspaces = [],
  activeWorkspaceId,
  onRunTerminalCommand,
}) => {
  const { t } = useI18n();

  // =========================================================================
  // RIGHT PANEL STATE: Remote Server / VPS User from Local Veron Data
  // =========================================================================
  const servers = useServers();
  const [selectedServerId, setSelectedServerId] = useState<string>('');
  const [serverCurrentPath, setServerCurrentPath] = useState<string>('');
  const [serverParentPath, setServerParentPath] = useState<string | null>(null);
  const [pathInput, setPathInput] = useState<string>('');
  const [serverFiles, setServerFiles] = useState<ServerFileItem[]>([]);
  const [isLoadingServer, setIsLoadingServer] = useState<boolean>(false);
  const [serverError, setServerError] = useState<string | null>(null);

  // =========================================================================
  // LEFT PANEL STATE: Local PC (Windows)
  // =========================================================================
  const [localItems, setLocalItems] = useState<LocalFileItem[]>([]);
  const [selectedItemIds, setSelectedItemIds] = useState<Set<string>>(new Set());
  const [localFolderLabel, setLocalFolderLabel] = useState<string>('');
  const [autoExtract, setAutoExtract] = useState<boolean>(true);
  const [isUploading, setIsUploading] = useState<boolean>(false);
  const [uploadProgress, setUploadProgress] = useState<{
    current: number;
    total: number;
    filename: string;
  } | null>(null);

  // Global toast notification
  const [statusNotification, setStatusNotification] = useState<{
    type: 'success' | 'error';
    message: string;
  } | null>(null);

  // The initial load runs when the modal opens. The workspace list is read
  // through a ref: adding it to the dependencies would reset the selected
  // server and the current path every time the workspaces changed.
  const workspacesRef = useLatest(workspaces);
  const activeWorkspaceIdRef = useLatest(activeWorkspaceId);

  // -------------------------------------------------------------------------
  // 2. Load Directory Contents (Remote Server over SSH or Local Fallback)
  // -------------------------------------------------------------------------
  const loadServerDirectory = useCallback(async (serverId: string, targetPath: string) => {
    if (!targetPath) return;
    setIsLoadingServer(true);
    setServerError(null);
    try {
      const res = await listServerFs(targetPath, serverId === 'local' ? undefined : serverId);
      setServerFiles(res.entries || []);
      setServerCurrentPath(res.current_path);
      setServerParentPath(res.parent_path || null);
      setPathInput(res.current_path);
    } catch (e: unknown) {
      setServerError(e instanceof Error ? e.message : 'Failed to load directory contents from server');
    } finally {
      setIsLoadingServer(false);
    }
  }, []);

  // -------------------------------------------------------------------------
  // 1. Initial Load: Retrieve Real Server Connections from Local Veron
  // -------------------------------------------------------------------------
  useEffect(() => {
    if (!isOpen) return;

    let isMounted = true;
    setIsLoadingServer(true);
    setServerError(null);

    loadServers()
      .then((srvList) => {
        if (!isMounted) return;

        if (srvList && srvList.length > 0) {
          // Pick first configured server
          const activeSrv = srvList[0];
          setSelectedServerId(activeSrv.id);
          const initialDir = activeSrv.default_cwd || (activeSrv.user === 'root' ? '/root' : `/home/${activeSrv.user}`);
          setServerCurrentPath(initialDir);
          setPathInput(initialDir);
          loadServerDirectory(activeSrv.id, initialDir);
        } else {
          // Fallback if no remote servers are configured in Veron
          setSelectedServerId('local');
          const activeWs =
            workspacesRef.current.find((w) => w.id === activeWorkspaceIdRef.current) ||
            workspacesRef.current[0];
          const fallbackPath = activeWs?.path || '/';
          setServerCurrentPath(fallbackPath);
          setPathInput(fallbackPath);
          loadServerDirectory('local', fallbackPath);
        }
      })
      .catch((err: unknown) => {
        if (!isMounted) return;
        setServerError(err instanceof Error ? err.message : 'Failed to load servers from Veron');
        setIsLoadingServer(false);
      });

    return () => {
      isMounted = false;
    };
  }, [isOpen, workspacesRef, activeWorkspaceIdRef, loadServerDirectory]);

  const handleSelectServer = (srvId: string) => {
    setSelectedServerId(srvId);
    if (srvId === 'local') {
      const p = workspaces[0]?.path || '/';
      setServerCurrentPath(p);
      setPathInput(p);
      loadServerDirectory('local', p);
      return;
    }

    const srv = servers.find((s) => s.id === srvId);
    if (srv) {
      const targetDir = srv.default_cwd || (srv.user === 'root' ? '/root' : `/home/${srv.user}`);
      setServerCurrentPath(targetDir);
      setPathInput(targetDir);
      loadServerDirectory(srv.id, targetDir);
    }
  };

  const handleGoUp = () => {
    if (serverParentPath) {
      loadServerDirectory(selectedServerId, serverParentPath);
    } else {
      const parts = serverCurrentPath.replace(/\/+$/, '').split('/');
      parts.pop();
      const parent = parts.join('/') || '/';
      loadServerDirectory(selectedServerId, parent);
    }
  };

  const handleApplyManualPath = () => {
    const clean = pathInput.trim();
    if (clean) {
      loadServerDirectory(selectedServerId, clean);
    }
  };

  const handleOpenFolder = (folderName: string) => {
    const cleanBase = serverCurrentPath.replace(/\/+$/, '');
    const nextPath = `${cleanBase}/${folderName}`;
    loadServerDirectory(selectedServerId, nextPath);
  };

  const handleCreateFolder = async (name: string) => {
    if (!name) return;

    try {
      await createServerFsFolder(
        serverCurrentPath,
        name,
        selectedServerId === 'local' ? undefined : selectedServerId
      );
      setServerError(null);
      setStatusNotification({
        type: 'success',
        message: `Folder "${name}" created on server`,
      });
      // Optimistically add new folder to list immediately
      setServerFiles((prev) => [
        { name, is_dir: true, size: 0, modified_ms: Date.now() },
        ...prev.filter((f) => f.name !== name),
      ]);
    } catch (e: any) {
      setServerError(e.message || 'Failed to create folder');
    }
  };

  const handleDeleteServerItem = async (itemName: string) => {
    const cleanBase = serverCurrentPath.replace(/\/+$/, '');
    const itemPath = `${cleanBase}/${itemName}`;
    const confirmed = window.confirm(
      t.transfer.deleteConfirm.replace('{name}', itemName)
    );
    if (!confirmed) return;

    try {
      await deleteServerFsItem(
        itemPath,
        selectedServerId === 'local' ? undefined : selectedServerId
      );
      setServerError(null);
      setStatusNotification({
        type: 'success',
        message: `Deleted "${itemName}" on server`,
      });
      // Optimistically remove item from list immediately
      setServerFiles((prev) => prev.filter((f) => f.name !== itemName));
    } catch (e: any) {
      setServerError(e.message || 'Failed to delete item');
    }
  };

  const handleCdInTerminal = () => {
    if (onRunTerminalCommand && serverCurrentPath) {
      onRunTerminalCommand(`cd "${serverCurrentPath}"\n`);
      setStatusNotification({
        type: 'success',
        message: `Navigated terminal to ${serverCurrentPath}`,
      });
    }
  };

  // -------------------------------------------------------------------------
  // 3. Local PC File & Folder Management (Windows)
  // -------------------------------------------------------------------------
  const processFiles = (files: FileList | File[], folderName = '') => {
    const fileArray = Array.from(files);
    if (fileArray.length === 0) return;

    const newItems: LocalFileItem[] = fileArray.map((file, idx) => {
      const rel = (file as any).webkitRelativePath || file.name;
      const isArch =
        file.name.toLowerCase().endsWith('.zip') ||
        file.name.toLowerCase().endsWith('.tar.gz') ||
        file.name.toLowerCase().endsWith('.tgz');

      return {
        id: `${file.name}-${file.size}-${file.lastModified}-${idx}`,
        file,
        name: file.name,
        relativePath: rel,
        size: file.size,
        isArchive: isArch,
      };
    });

    setLocalItems((prev) => {
      const existingIds = new Set(prev.map((i) => i.id));
      const filtered = newItems.filter((i) => !existingIds.has(i.id));
      return [...prev, ...filtered];
    });

    setSelectedItemIds((prev) => {
      const next = new Set(prev);
      for (const item of newItems) {
        next.add(item.id);
      }
      return next;
    });

    if (folderName) {
      setLocalFolderLabel(folderName);
    } else if (fileArray.length > 0 && (fileArray[0] as any).webkitRelativePath) {
      const parts = (fileArray[0] as any).webkitRelativePath.split('/');
      setLocalFolderLabel(parts[0] || 'Selected Folder');
    }

    setStatusNotification(null);
  };

  const clearLocalItems = () => {
    setLocalItems([]);
    setSelectedItemIds(new Set());
    setLocalFolderLabel('');
  };

  const handleToggleSelectAll = (filteredIds: string[]) => {
    if (selectedItemIds.size === filteredIds.length && filteredIds.length > 0) {
      setSelectedItemIds(new Set());
    } else {
      setSelectedItemIds(new Set(filteredIds));
    }
  };

  const handleToggleItemChecked = (id: string) => {
    setSelectedItemIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) {
        next.delete(id);
      } else {
        next.add(id);
      }
      return next;
    });
  };

  const handleRemoveLocalItem = (id: string) => {
    setLocalItems((prev) => prev.filter((i) => i.id !== id));
    setSelectedItemIds((prev) => {
      const next = new Set(prev);
      next.delete(id);
      return next;
    });
  };

  // -------------------------------------------------------------------------
  // 4. Upload Selected Files to Remote Server / Local Path
  // -------------------------------------------------------------------------
  const handleTransferToServer = async () => {
    const itemsToUpload = localItems.filter((i) => selectedItemIds.has(i.id));
    if (itemsToUpload.length === 0 || !serverCurrentPath) return;

    setIsUploading(true);
    setStatusNotification(null);

    let uploadedCount = 0;
    let totalFilesExtracted = 0;

    try {
      for (let idx = 0; idx < itemsToUpload.length; idx++) {
        const item = itemsToUpload[idx];
        setUploadProgress({
          current: idx + 1,
          total: itemsToUpload.length,
          filename: item.name,
        });

        const res = await uploadServerFs(
          serverCurrentPath,
          item.file,
          autoExtract,
          selectedServerId === 'local' ? undefined : selectedServerId
        );
        uploadedCount++;
        if (res.extracted) {
          totalFilesExtracted += res.file_count || 1;
        }

        // Incrementally remove each uploaded item from queue
        setLocalItems((prev) => prev.filter((i) => i.id !== item.id));
        setSelectedItemIds((prev) => {
          const next = new Set(prev);
          next.delete(item.id);
          return next;
        });
      }

      const successMsg =
        totalFilesExtracted > 0
          ? `${t.transfer.uploadExtracted.replace('{count}', String(totalFilesExtracted))} -> ${serverCurrentPath}`
          : `${t.transfer.uploadSuccess} (${uploadedCount} items) -> ${serverCurrentPath}`;

      setStatusNotification({
        type: 'success',
        message: successMsg,
      });

      // Optimistically add uploaded non-archive items to the file list
      const nonArchiveItems = itemsToUpload
        .filter((item) => !(item.isArchive && autoExtract))
        .map((item) => ({
          name: item.name,
          is_dir: false,
          size: item.size,
          modified_ms: Date.now(),
        }));
      if (nonArchiveItems.length > 0) {
        setServerFiles((prev) => {
          const names = new Set(nonArchiveItems.map((n) => n.name));
          return [...nonArchiveItems, ...prev.filter((p) => !names.has(p.name))];
        });
      }

      // If archives were unpacked, refresh to discover extracted items
      if (totalFilesExtracted > 0) {
        setTimeout(() => {
          loadServerDirectory(selectedServerId, serverCurrentPath);
        }, 300);
      }
    } catch (e: any) {
      setStatusNotification({
        type: 'error',
        message: e.message || 'Transfer failed',
      });
    } finally {
      setIsUploading(false);
      setUploadProgress(null);
    }
  };

  if (!isOpen) return null;

  return (
    <div
      role="dialog"
      aria-modal="true"
      className="fixed inset-0 z-50 flex items-center justify-center p-2 sm:p-4 bg-veron-overlay backdrop-blur-md animate-overlay-in select-none"
      onClick={onClose}
    >
      <div
        className="w-full max-w-6xl bg-veron-card border border-veron-border rounded-2xl shadow-pop flex flex-col overflow-hidden h-[92vh] max-h-[860px] animate-dialog-in will-change-transform"
        onClick={(e) => e.stopPropagation()}
      >
        {/* ================================================================= */}
        {/* MODAL HEADER                                                      */}
        {/* ================================================================= */}
        <div className="flex items-center justify-between px-5 py-3 border-b border-veron-border bg-veron-cardHeader shrink-0">
          <div className="flex items-center gap-3">
            <div className="p-2 rounded-xl bg-accent/15 text-accent shadow-sm">
              <FolderSync className="w-5 h-5 stroke-[2.5]" />
            </div>
            <div>
              <div className="flex items-center gap-2">
                <h2 className="text-sm font-bold text-veron-text">
                  {t.transfer.modalTitle}
                </h2>
                <span className="text-[10px] px-2 py-0.5 rounded-full bg-accent/20 text-accent font-mono font-semibold">
                  Windows ⇄ Linux VPS
                </span>
              </div>
              <p className="text-xs text-veron-muted mt-0.5">
                {t.transfer.modalSubtitle}
              </p>
            </div>
          </div>

          <button
            onClick={onClose}
            className="p-1.5 rounded-lg text-veron-muted hover:text-veron-text hover:bg-veron-hover transition-colors press-scale"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* ================================================================= */}
        {/* TWO-PANEL BODY (Left: Local Windows PC | Right: Linux VPS User)    */}
        {/* ================================================================= */}
        <div className="flex-1 grid grid-cols-1 md:grid-cols-2 divide-y md:divide-y-0 md:divide-x divide-veron-border min-h-0 overflow-hidden">
          <FileTransferLocalPanel
            localItems={localItems}
            selectedItemIds={selectedItemIds}
            localFolderLabel={localFolderLabel}
            autoExtract={autoExtract}
            setAutoExtract={setAutoExtract}
            isUploading={isUploading}
            uploadProgress={uploadProgress}
            serverCurrentPath={serverCurrentPath}
            onProcessFiles={processFiles}
            onClearLocalItems={clearLocalItems}
            onToggleSelectAll={handleToggleSelectAll}
            onToggleItemChecked={handleToggleItemChecked}
            onRemoveLocalItem={handleRemoveLocalItem}
            onTransferToServer={handleTransferToServer}
          />

          <FileTransferRemotePanel
            servers={servers}
            selectedServerId={selectedServerId}
            serverCurrentPath={serverCurrentPath}
            serverFiles={serverFiles}
            isLoadingServer={isLoadingServer}
            serverError={serverError}
            pathInput={pathInput}
            setPathInput={setPathInput}
            onSelectServer={handleSelectServer}
            onGoUp={handleGoUp}
            onApplyManualPath={handleApplyManualPath}
            onOpenFolder={handleOpenFolder}
            onCreateFolder={handleCreateFolder}
            onDeleteServerItem={handleDeleteServerItem}
            onRefresh={() => loadServerDirectory(selectedServerId, serverCurrentPath)}
            onCdInTerminal={onRunTerminalCommand ? handleCdInTerminal : undefined}
            onClearError={() => setServerError(null)}
          />
        </div>

        {/* ================================================================= */}
        {/* GLOBAL STATUS NOTIFICATION TOAST                                  */}
        {/* ================================================================= */}
        {statusNotification && (
          <div
            className={`px-5 py-2.5 border-t text-xs flex items-center justify-between shrink-0 ${
              statusNotification.type === 'success'
                ? 'bg-veron-success/15 border-veron-success/30 text-veron-success'
                : 'bg-veron-dangerSoft border-veron-danger/30 text-veron-danger'
            }`}
          >
            <div className="flex items-center gap-2">
              {statusNotification.type === 'success' ? (
                <Check className="w-4 h-4 shrink-0" />
              ) : (
                <AlertCircle className="w-4 h-4 shrink-0" />
              )}
              <span>{statusNotification.message}</span>
            </div>
            <button
              onClick={() => setStatusNotification(null)}
              className="p-1 hover:opacity-80"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        )}
      </div>
    </div>
  );
};
