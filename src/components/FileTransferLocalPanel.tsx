import React, { useState, useRef, useMemo } from 'react';
import {
  FolderArchive,
  FileText,
  Folder,
  Trash2,
  X,
  Loader2,
  Archive,
  ArrowRight,
  Laptop,
  CheckSquare,
  Square,
  Search,
} from 'lucide-react';
import { useI18n } from '../i18n';
import { formatFileSize } from '../utils/sessionUtils';
import type { LocalFileItem } from './FileTransferModal';

export interface FileTransferLocalPanelProps {
  localItems: LocalFileItem[];
  selectedItemIds: Set<string>;
  localFolderLabel: string;
  autoExtract: boolean;
  setAutoExtract: (autoExtract: boolean) => void;
  isUploading: boolean;
  uploadProgress: { current: number; total: number; filename: string } | null;
  serverCurrentPath: string;
  onProcessFiles: (files: FileList | File[], folderName?: string) => void;
  onClearLocalItems: () => void;
  onToggleSelectAll: (filteredIds: string[]) => void;
  onToggleItemChecked: (id: string) => void;
  onRemoveLocalItem: (id: string) => void;
  onTransferToServer: () => void;
}

export const FileTransferLocalPanel: React.FC<FileTransferLocalPanelProps> = ({
  localItems,
  selectedItemIds,
  localFolderLabel,
  autoExtract,
  setAutoExtract,
  isUploading,
  uploadProgress,
  serverCurrentPath,
  onProcessFiles,
  onClearLocalItems,
  onToggleSelectAll,
  onToggleItemChecked,
  onRemoveLocalItem,
  onTransferToServer,
}) => {
  const { t } = useI18n();
  const [filterQuery, setFilterQuery] = useState<string>('');
  const fileInputRef = useRef<HTMLInputElement>(null);
  const folderInputRef = useRef<HTMLInputElement>(null);

  const filteredLocalItems = useMemo(() => {
    if (!filterQuery.trim()) return localItems;
    const q = filterQuery.toLowerCase();
    return localItems.filter(
      (item) =>
        item.name.toLowerCase().includes(q) ||
        item.relativePath.toLowerCase().includes(q)
    );
  }, [localItems, filterQuery]);

  const selectedCount = selectedItemIds.size;
  const totalSelectedBytes = useMemo(() => {
    return localItems
      .filter((i) => selectedItemIds.has(i.id))
      .reduce((acc, curr) => acc + curr.size, 0);
  }, [localItems, selectedItemIds]);

  const handleFolderChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    if (e.target.files && e.target.files.length > 0) {
      const files = e.target.files;
      const firstRel = files[0]?.webkitRelativePath || '';
      const rootFolder = firstRel.split('/')[0] || 'Selected Folder';
      onProcessFiles(files, rootFolder);
    }
  };

  const handleFilesChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    if (e.target.files && e.target.files.length > 0) {
      onProcessFiles(e.target.files);
    }
  };

  const handleDrop = (e: React.DragEvent) => {
    e.preventDefault();
    if (e.dataTransfer.files && e.dataTransfer.files.length > 0) {
      onProcessFiles(e.dataTransfer.files);
    }
  };

  const handleClear = () => {
    if (fileInputRef.current) fileInputRef.current.value = '';
    if (folderInputRef.current) folderInputRef.current.value = '';
    onClearLocalItems();
  };

  return (
    <div className="flex flex-col h-full min-h-0 bg-veron-bg/40 p-4 space-y-3 overflow-hidden">
      {/* Header: Title & Picker Buttons */}
      <div className="flex flex-wrap items-center justify-between gap-2 shrink-0">
        <div className="flex items-center gap-2">
          <Laptop className="w-4 h-4 text-sky-400" />
          <span className="text-xs font-bold text-veron-text uppercase tracking-wider">
            {t.transfer.localSide}
          </span>
        </div>

        <div className="flex items-center gap-1.5">
          {/* Pick Folder Button */}
          <button
            type="button"
            onClick={() => folderInputRef.current?.click()}
            className="px-2.5 py-1.5 rounded-xl bg-veron-elevated hover:bg-veron-hover border border-veron-border text-xs font-medium text-veron-text transition-colors flex items-center gap-1.5 press-scale"
          >
            <Folder className="w-3.5 h-3.5 text-accent" />
            <span>{t.transfer.selectFolder}</span>
          </button>

          {/* Pick Files Button */}
          <button
            type="button"
            onClick={() => fileInputRef.current?.click()}
            className="px-2.5 py-1.5 rounded-xl bg-veron-elevated hover:bg-veron-hover border border-veron-border text-xs font-medium text-veron-text transition-colors flex items-center gap-1.5 press-scale"
          >
            <FileText className="w-3.5 h-3.5 text-sky-400" />
            <span>{t.transfer.selectLocalFiles}</span>
          </button>

          {localItems.length > 0 && (
            <button
              type="button"
              onClick={handleClear}
              className="p-1.5 rounded-lg text-veron-danger hover:bg-veron-dangerSoft transition-colors"
              title={t.transfer.clearSelection}
            >
              <Trash2 className="w-3.5 h-3.5" />
            </button>
          )}
        </div>

        {/* Hidden file & folder inputs */}
        <input
          ref={fileInputRef}
          type="file"
          multiple
          className="hidden"
          onChange={handleFilesChange}
        />
        <input
          ref={folderInputRef}
          type="file"
          // @ts-ignore
          webkitdirectory=""
          directory=""
          multiple
          className="hidden"
          onChange={handleFolderChange}
        />
      </div>

      {/* Drag & Drop Zone */}
      <div
        onDragOver={(e) => e.preventDefault()}
        onDrop={handleDrop}
        onClick={() => fileInputRef.current?.click()}
        className="border-2 border-dashed border-veron-border hover:border-accent/70 rounded-xl py-3 px-4 flex items-center justify-center gap-3 cursor-pointer transition-all bg-veron-elevated/25 hover:bg-veron-elevated/50 group shrink-0"
      >
        <div className="p-2 rounded-lg bg-accent/10 text-accent group-hover:scale-105 transition-transform shrink-0">
          <Archive className="w-5 h-5" />
        </div>
        <div className="text-left">
          <div className="text-xs font-semibold text-veron-text">
            {t.transfer.dropZoneText}
          </div>
          <div className="text-[10px] text-veron-muted mt-0.5">
            {t.transfer.dropZoneHint}
          </div>
        </div>
      </div>

      {/* Local Explorer Toolbar & Checkbox List */}
      <div className="flex-1 flex flex-col min-h-0 border border-veron-border rounded-xl bg-veron-elevated/50 overflow-hidden">
        {/* Explorer Table Header */}
        <div className="px-3 py-2 border-b border-veron-border bg-veron-cardHeader flex items-center justify-between text-xs text-veron-muted font-medium shrink-0">
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => onToggleSelectAll(filteredLocalItems.map((i) => i.id))}
              disabled={filteredLocalItems.length === 0}
              className="flex items-center gap-1.5 text-veron-text hover:text-accent transition-colors disabled:opacity-40"
              title={t.transfer.selectAll}
            >
              {selectedCount > 0 && selectedCount === filteredLocalItems.length ? (
                <CheckSquare className="w-4 h-4 text-accent" />
              ) : (
                <Square className="w-4 h-4 text-veron-muted" />
              )}
              <span className="text-[11px] font-semibold">{t.transfer.selectAll}</span>
            </button>
            {localFolderLabel && (
              <span className="text-[11px] px-2 py-0.5 rounded bg-accent/15 text-accent font-mono truncate max-w-[160px] inline-flex items-center gap-1">
                <Folder className="w-3.5 h-3.5 inline shrink-0" />
                <span className="truncate">{localFolderLabel}</span>
              </span>
            )}
          </div>

          <div className="flex items-center gap-2">
            {localItems.length > 5 && (
              <div className="relative">
                <Search className="w-3 h-3 text-veron-muted absolute left-2 top-1.5" />
                <input
                  type="text"
                  value={filterQuery}
                  onChange={(e) => setFilterQuery(e.target.value)}
                  placeholder={t.transfer.filterPlaceholder}
                  className="w-28 sm:w-36 pl-6 pr-2 py-0.5 text-[11px] bg-veron-bg rounded border border-veron-border text-veron-text outline-none focus:border-accent"
                />
              </div>
            )}
            <span className="text-[11px] font-mono text-veron-muted">
              {selectedCount}/{localItems.length} ({formatFileSize(totalSelectedBytes)})
            </span>
          </div>
        </div>

        {/* Scrollable File List with Checkboxes */}
        <div className="flex-1 overflow-y-auto divide-y divide-veron-borderSubtle custom-scrollbar p-1">
          {localItems.length === 0 ? (
            <div className="h-full flex flex-col items-center justify-center text-center p-6 text-xs text-veron-muted space-y-2">
              <Laptop className="w-8 h-8 text-veron-muted/50" />
              <div>{t.transfer.noLocalFiles}</div>
            </div>
          ) : filteredLocalItems.length === 0 ? (
            <div className="h-full flex items-center justify-center text-xs text-veron-muted">
              No files matched filter
            </div>
          ) : (
            filteredLocalItems.map((item) => {
              const isChecked = selectedItemIds.has(item.id);
              return (
                <div
                  key={item.id}
                  onClick={() => onToggleItemChecked(item.id)}
                  className={`flex items-center justify-between px-2.5 py-1.5 text-xs rounded transition-colors cursor-pointer select-none ${
                    isChecked
                      ? 'bg-accent/10 hover:bg-accent/15 text-veron-text'
                      : 'hover:bg-veron-hover text-veron-muted'
                  }`}
                >
                  <div className="flex items-center gap-2.5 min-w-0">
                    {isChecked ? (
                      <CheckSquare className="w-4 h-4 text-accent shrink-0" />
                    ) : (
                      <Square className="w-4 h-4 text-veron-muted shrink-0" />
                    )}

                    {item.isArchive ? (
                      <FolderArchive className="w-3.5 h-3.5 text-veron-warning shrink-0" />
                    ) : item.relativePath.includes('/') ? (
                      <Folder className="w-3.5 h-3.5 text-accent shrink-0" />
                    ) : (
                      <FileText className="w-3.5 h-3.5 text-sky-400 shrink-0" />
                    )}

                    <span className="font-mono text-[11px] truncate">
                      {item.relativePath}
                    </span>
                  </div>

                  <div className="flex items-center gap-2 shrink-0 ml-2">
                    <span className="text-[10px] text-veron-muted font-mono">
                      {formatFileSize(item.size)}
                    </span>
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        onRemoveLocalItem(item.id);
                      }}
                      className="p-1 rounded text-veron-muted hover:text-veron-danger transition-colors"
                    >
                      <X className="w-3 h-3" />
                    </button>
                  </div>
                </div>
              );
            })
          )}
        </div>
      </div>

      {/* Bottom Options & CTA */}
      <div className="space-y-2.5 shrink-0">
        <div className="p-2.5 rounded-xl bg-veron-elevated border border-veron-border flex items-start gap-2.5">
          <input
            id="autoExtractLocal"
            type="checkbox"
            checked={autoExtract}
            onChange={(e) => setAutoExtract(e.target.checked)}
            className="mt-0.5 rounded border-veron-border text-accent focus:ring-accent"
          />
          <label htmlFor="autoExtractLocal" className="cursor-pointer select-none">
            <div className="text-xs font-semibold text-veron-text">
              {t.transfer.autoExtractCheckbox}
            </div>
            <div className="text-[10px] text-veron-muted mt-0.5">
              {t.transfer.autoExtractHint}
            </div>
          </label>
        </div>

        {/* Transfer to Server Action Button */}
        <button
          type="button"
          onClick={onTransferToServer}
          disabled={selectedCount === 0 || isUploading}
          className={`w-full py-2.5 px-4 rounded-xl text-xs font-bold shadow-card transition-all press-scale flex items-center justify-center gap-2 ${
            selectedCount > 0 && !isUploading
              ? 'bg-accent text-accent-fg hover:opacity-90'
              : 'bg-veron-elevated text-veron-muted border border-veron-border cursor-not-allowed'
          }`}
        >
          {isUploading ? (
            <>
              <Loader2 className="w-4 h-4 animate-spin" />
              <span>
                {uploadProgress
                  ? `${t.transfer.uploading} (${uploadProgress.current}/${uploadProgress.total} - ${uploadProgress.filename})`
                  : t.transfer.uploading}
              </span>
            </>
          ) : (
            <>
              <span>
                {t.transfer.uploadButton} ({selectedCount} items -&gt; {serverCurrentPath})
              </span>
              <ArrowRight className="w-4 h-4" />
            </>
          )}
        </button>
      </div>
    </div>
  );
};
