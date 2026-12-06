import React, { useEffect, useState } from 'react';
import { X, Copy, Check, Download, Trash2, ExternalLink } from 'lucide-react';
import { CaptureItem } from '../services/api';

interface CapturePreviewModalProps {
  item: CaptureItem | null;
  onClose: () => void;
  onCopyPath: (path: string) => void;
  onDelete: (filename: string) => void;
}

function formatBytes(bytes: number): string {
  if (bytes === 0) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function formatDate(ts: number): string {
  if (!ts) return '—';
  const d = new Date(ts > 1e11 ? ts : ts * 1000);
  return d.toLocaleString(undefined, {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
  });
}

export const CapturePreviewModal: React.FC<CapturePreviewModalProps> = ({
  item,
  onClose,
  onCopyPath,
  onDelete,
}) => {
  const [copied, setCopied] = useState(false);
  const [isConfirmingDelete, setIsConfirmingDelete] = useState(false);

  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        onClose();
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [onClose]);

  if (!item) return null;

  const handleCopy = () => {
    onCopyPath(item.file_path);
    setCopied(true);
    setTimeout(() => setCopied(false), 1500);
  };

  const handleDelete = () => {
    if (!isConfirmingDelete) {
      setIsConfirmingDelete(true);
      return;
    }
    onDelete(item.filename);
    onClose();
  };

  const handleDownload = () => {
    const link = document.createElement('a');
    link.href = item.url;
    link.download = item.filename;
    document.body.appendChild(link);
    link.click();
    document.body.removeChild(link);
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      className="fixed inset-0 z-50 flex items-center justify-center bg-veron-overlay backdrop-blur-md p-4 animate-fade-in select-none"
      onClick={onClose}
    >
      <div
        className="relative max-w-5xl w-full max-h-[92vh] flex flex-col bg-veron-elevated/95 border border-veron-borderStrong rounded-2xl shadow-pop overflow-hidden animate-scale-up"
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div className="flex items-center justify-between px-5 py-3.5 border-b border-veron-border bg-veron-bg/60">
          <div className="flex flex-col min-w-0 pr-4">
            <h3 className="text-sm font-semibold text-veron-text truncate font-mono" title={item.filename}>
              {item.filename}
            </h3>
            <span className="text-xs text-veron-muted mt-0.5">
              {formatDate(item.modified_ts)} · {formatBytes(item.size_bytes)}
            </span>
          </div>

          <div className="flex items-center gap-2 shrink-0">
            {/* Direct Open in new tab */}
            <a
              href={item.url}
              target="_blank"
              rel="noreferrer"
              className="p-1.5 rounded-lg text-veron-muted hover:text-veron-text hover:bg-veron-control transition-colors"
              title="Открыть в новой вкладке"
            >
              <ExternalLink className="w-4 h-4" />
            </a>

            {/* Close */}
            <button
              type="button"
              onClick={onClose}
              className="p-1.5 rounded-lg text-veron-muted hover:text-veron-text hover:bg-veron-control transition-colors"
              title="Закрыть (Esc)"
            >
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        {/* Image Preview Container */}
        <div className="flex-1 min-h-[200px] max-h-[68vh] p-4 flex items-center justify-center bg-veron-overlay overflow-auto">
          <img
            src={item.url}
            alt={item.filename}
            className="max-w-full max-h-[64vh] object-contain rounded-lg shadow-panel border border-veron-borderSubtle"
          />
        </div>

        {/* Footer actions */}
        <div className="flex items-center justify-between px-5 py-3 border-t border-veron-border bg-veron-bg/80">
          <div className="text-xs text-veron-muted font-mono truncate max-w-[50%] select-all" title={item.file_path}>
            {item.file_path}
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={handleCopy}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-xl bg-veron-control hover:bg-veron-controlHover border border-veron-border text-xs font-medium text-veron-text transition-all press-scale"
              title="Скопировать абсолютный путь файла"
            >
              {copied ? <Check className="w-3.5 h-3.5 text-veron-success" /> : <Copy className="w-3.5 h-3.5" />}
              <span>{copied ? 'Скопировано!' : 'Копировать путь'}</span>
            </button>

            <button
              type="button"
              onClick={handleDownload}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-xl bg-veron-control hover:bg-veron-controlHover border border-veron-border text-xs font-medium text-veron-text transition-all press-scale"
              title="Скачать файл"
            >
              <Download className="w-3.5 h-3.5" />
              <span>Скачать</span>
            </button>

            <button
              type="button"
              onClick={handleDelete}
              className={`flex items-center gap-1.5 px-3 py-1.5 rounded-xl text-xs font-medium transition-all press-scale ${
                isConfirmingDelete
                  ? 'bg-veron-danger text-veron-text animate-pulse'
                  : 'bg-veron-dangerSoft hover:bg-veron-danger/20 text-veron-danger border border-veron-danger/20'
              }`}
              title="Удалить снимок"
            >
              <Trash2 className="w-3.5 h-3.5" />
              <span>{isConfirmingDelete ? 'Удалить?' : 'Удалить'}</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
