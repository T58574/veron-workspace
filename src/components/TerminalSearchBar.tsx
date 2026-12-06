import React, { useEffect, useRef } from 'react';
import { Search, ChevronUp, ChevronDown, X } from 'lucide-react';

interface TerminalSearchBarProps {
  isOpen: boolean;
  searchQuery: string;
  onSearchQueryChange: (query: string) => void;
  searchMatchIndex: number;
  searchMatchTotal: number;
  searchCaseSensitive: boolean;
  onToggleCaseSensitive: () => void;
  searchRegex: boolean;
  onToggleRegex: () => void;
  onSearchNext: (query?: string, caseSens?: boolean, regex?: boolean) => void;
  onSearchPrev: (query?: string, caseSens?: boolean, regex?: boolean) => void;
  onClose: () => void;
}

export const TerminalSearchBar: React.FC<TerminalSearchBarProps> = ({
  isOpen,
  searchQuery,
  onSearchQueryChange,
  searchMatchIndex,
  searchMatchTotal,
  searchCaseSensitive,
  onToggleCaseSensitive,
  searchRegex,
  onToggleRegex,
  onSearchNext,
  onSearchPrev,
  onClose,
}) => {
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (isOpen) {
      setTimeout(() => {
        inputRef.current?.focus();
        inputRef.current?.select();
      }, 50);
    }
  }, [isOpen]);

  if (!isOpen) return null;

  return (
    <div
      onClick={(e) => e.stopPropagation()}
      onMouseDown={(e) => e.stopPropagation()}
      className="absolute top-2 right-4 z-40 flex items-center gap-1.5 p-1.5 rounded-xl bg-veron-elevated/95 backdrop-blur-md border border-accent/40 shadow-pop text-xs text-veron-text select-none animate-dropdown-in"
    >
      <Search className="w-3.5 h-3.5 text-accent shrink-0 ml-1" />
      <input
        ref={inputRef}
        type="text"
        value={searchQuery}
        onChange={(e) => onSearchQueryChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Enter') {
            e.preventDefault();
            if (e.shiftKey) {
              onSearchPrev();
            } else {
              onSearchNext();
            }
          } else if (e.key === 'Escape') {
            e.preventDefault();
            onClose();
          }
        }}
        placeholder="Search buffer..."
        className="bg-veron-bg border border-veron-border focus:border-accent text-veron-text placeholder-veron-muted rounded px-2 py-0.5 text-xs outline-none w-36 sm:w-48 font-mono"
        autoFocus
      />

      {/* Match Counter Badge */}
      <span className="text-[10px] font-mono text-veron-muted min-w-8 text-center shrink-0">
        {searchQuery
          ? searchMatchTotal > 0
            ? `${searchMatchIndex >= 0 ? searchMatchIndex + 1 : '?'}/${searchMatchTotal}`
            : '0/0'
          : ''}
      </span>

      {/* Prev Match Button */}
      <button
        type="button"
        onClick={() => onSearchPrev()}
        title="Previous match (Shift+Enter)"
        className="p-1 rounded hover:bg-veron-hover text-veron-muted hover:text-veron-text transition-colors press-scale"
      >
        <ChevronUp className="w-3.5 h-3.5" />
      </button>

      {/* Next Match Button */}
      <button
        type="button"
        onClick={() => onSearchNext()}
        title="Next match (Enter)"
        className="p-1 rounded hover:bg-veron-hover text-veron-muted hover:text-veron-text transition-colors press-scale"
      >
        <ChevronDown className="w-3.5 h-3.5" />
      </button>

      {/* Case Sensitive Toggle */}
      <button
        type="button"
        onClick={onToggleCaseSensitive}
        title={searchCaseSensitive ? 'Case Sensitive: ON' : 'Case Sensitive: OFF'}
        className={`px-1.5 py-0.5 rounded text-[10px] font-mono font-bold transition-all press-scale ${
          searchCaseSensitive
            ? 'bg-accent/20 text-accent border border-accent/40'
            : 'text-veron-muted hover:text-veron-text hover:bg-veron-hover'
        }`}
      >
        Aa
      </button>

      {/* Regex Toggle */}
      <button
        type="button"
        onClick={onToggleRegex}
        title={searchRegex ? 'Regular Expression: ON' : 'Regular Expression: OFF'}
        className={`px-1.5 py-0.5 rounded text-[10px] font-mono font-bold transition-all press-scale ${
          searchRegex
            ? 'bg-accent/20 text-accent border border-accent/40'
            : 'text-veron-muted hover:text-veron-text hover:bg-veron-hover'
        }`}
      >
        .*
      </button>

      {/* Close Search */}
      <button
        type="button"
        onClick={onClose}
        title="Close search (Esc)"
        className="p-1 rounded hover:bg-veron-hover text-veron-muted hover:text-veron-danger transition-colors press-scale ml-0.5"
      >
        <X className="w-3.5 h-3.5" />
      </button>
    </div>
  );
};
