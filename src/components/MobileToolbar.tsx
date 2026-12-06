import React, { useState } from 'react';
import { CornerDownLeft, Send } from 'lucide-react';
import { useI18n } from '../i18n';

interface MobileToolbarProps {
  onSendKey: (seq: string) => void;
  onSendInput: (text: string) => void;
}

export const MobileToolbar: React.FC<MobileToolbarProps> = ({
  onSendKey,
  onSendInput,
}) => {
  const { t } = useI18n();
  const [quickInput, setQuickInput] = useState('');

  const handleQuickSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!quickInput.trim()) return;
    onSendInput(quickInput + '\r');
    setQuickInput('');
  };

  return (
    <>
      {/* Mobile Developer Toolbar */}
      <div className="shrink-0 bg-veron-sidebar border-t border-veron-border px-2 py-1.5 flex items-center gap-1 overflow-x-auto no-scrollbar">
        <button
          onClick={() => onSendKey('\x1b')}
          className="px-2.5 py-1 bg-veron-control hover:bg-veron-controlHover text-veron-text rounded text-[11px] font-mono shrink-0 active:bg-accent active:text-accent-fg transition-colors"
        >
          ESC
        </button>
        <button
          onClick={() => onSendKey('\t')}
          className="px-2.5 py-1 bg-veron-control hover:bg-veron-controlHover text-veron-text rounded text-[11px] font-mono shrink-0 active:bg-accent active:text-accent-fg transition-colors"
        >
          TAB
        </button>
        <button
          onClick={() => onSendKey('\x03')}
          className="px-2.5 py-1 bg-veron-dangerSoft border border-veron-danger/30 hover:bg-veron-danger/20 text-veron-danger rounded text-[11px] font-mono shrink-0 active:scale-95 transition-all"
        >
          CTRL+C
        </button>
        <button
          onClick={() => onSendKey('\x1a')}
          className="px-2 py-1 bg-veron-control hover:bg-veron-controlHover text-veron-text rounded text-[11px] font-mono shrink-0"
        >
          CTRL+Z
        </button>
        <button
          onClick={() => onSendKey('\x1b[A')}
          className="px-2.5 py-1 bg-veron-control hover:bg-veron-controlHover text-veron-text rounded text-[11px] font-mono shrink-0"
        >
          ▲
        </button>
        <button
          onClick={() => onSendKey('\x1b[B')}
          className="px-2.5 py-1 bg-veron-control hover:bg-veron-controlHover text-veron-text rounded text-[11px] font-mono shrink-0"
        >
          ▼
        </button>
        <button
          onClick={() => onSendKey('\x1b[D')}
          className="px-2.5 py-1 bg-veron-control hover:bg-veron-controlHover text-veron-text rounded text-[11px] font-mono shrink-0"
        >
          ◀
        </button>
        <button
          onClick={() => onSendKey('\x1b[C')}
          className="px-2.5 py-1 bg-veron-control hover:bg-veron-controlHover text-veron-text rounded text-[11px] font-mono shrink-0"
        >
          ▶
        </button>
        <button
          onClick={() => onSendKey('clear\r')}
          className="px-2 py-1 bg-veron-control hover:bg-veron-controlHover text-veron-muted rounded text-[11px] font-mono shrink-0"
        >
          Clear
        </button>
        <button
          onClick={() => onSendKey('\r')}
          className="px-3 py-1 bg-accent hover:bg-accent-hover text-accent-fg font-semibold rounded text-[11px] font-mono shrink-0 flex items-center gap-1"
        >
          <CornerDownLeft className="w-3 h-3" />
        </button>
      </div>

      {/* Direct Mobile Command Line Input */}
      <form
        onSubmit={handleQuickSubmit}
        className="shrink-0 flex items-center gap-2 p-2 bg-veron-sidebar border-t border-veron-border"
      >
        <input
          type="text"
          placeholder={t.mobile.inputPlaceholder}
          value={quickInput}
          onChange={(e) => setQuickInput(e.target.value)}
          className="flex-1 bg-veron-card border border-veron-border rounded-xl px-3 py-2 text-xs font-mono text-veron-text placeholder:text-veron-faint outline-none focus:border-accent transition-colors"
        />
        <button
          type="submit"
          disabled={!quickInput.trim()}
          className="p-2 bg-accent disabled:opacity-30 hover:bg-accent-hover text-accent-fg font-semibold rounded-lg transition-all"
        >
          <Send className="w-3.5 h-3.5" />
        </button>
      </form>
    </>
  );
};
