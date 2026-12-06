import React from 'react';
import { Clock, X, Trash2 } from 'lucide-react';

interface BrowserHistoryModalProps {
  isOpen: boolean;
  onClose: () => void;
  title: string;
  onClear: () => void;
}

export const BrowserHistoryModal: React.FC<BrowserHistoryModalProps> = ({
  isOpen,
  onClose,
  title,
  onClear,
}) => {
  if (!isOpen) return null;

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label={title}
      className="fixed inset-0 z-50 bg-veron-overlay backdrop-blur-sm flex items-center justify-center p-4 animate-overlay-in"
    >
      <div className="w-full max-w-md bg-veron-elevated border border-veron-border rounded-2xl p-6 shadow-pop animate-dialog-in">
        <div className="flex items-center justify-between mb-4">
          <div className="flex items-center gap-2.5">
            <Clock className="w-4 h-4 text-veron-muted" />
            <h3 className="text-sm font-semibold text-veron-text">{title}</h3>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="text-veron-muted hover:text-veron-text p-1 rounded-lg hover:bg-veron-control transition-colors"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <p className="text-xs text-veron-muted mb-6 leading-relaxed">
          История переходов сохраняется локально в текущей сессии встроенного браузера.
        </p>

        <div className="rounded-xl bg-veron-card border border-veron-borderSubtle p-4 text-center mb-6">
          <span className="text-xs text-veron-muted/80">Активных записей сессии: 0</span>
        </div>

        <div className="flex items-center justify-end gap-2.5">
          <button
            type="button"
            onClick={onClear}
            className="flex items-center gap-1.5 px-3 py-1.5 rounded-xl bg-veron-dangerSoft hover:bg-veron-danger/20 text-veron-danger border border-veron-danger/25 text-xs font-medium transition-all"
          >
            <Trash2 className="w-3.5 h-3.5" />
            <span>Очистить</span>
          </button>
          <button
            type="button"
            onClick={onClose}
            className="px-4 py-1.5 rounded-xl bg-veron-control hover:bg-veron-controlHover text-xs font-medium text-veron-text transition-all"
          >
            Закрыть
          </button>
        </div>
      </div>
    </div>
  );
};
