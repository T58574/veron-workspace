import React from 'react';
import { Search, X } from 'lucide-react';

/**
 * Unified search field.
 *
 * Settings and Captures used to have their own slightly different
 * search input — this makes them pixel-identical.
 */
export interface SearchFieldProps {
  value: string;
  onChange: (value: string) => void;
  placeholder: string;
  /** Extra classes for the wrapper (width overrides etc.). */
  className?: string;
  autoFocus?: boolean;
}

export const SearchField: React.FC<SearchFieldProps> = ({
  value,
  onChange,
  placeholder,
  className = '',
  autoFocus = false,
}) => (
  <div className={`relative ${className}`}>
    <Search className="w-3.5 h-3.5 absolute left-3 top-1/2 -translate-y-1/2 text-veron-muted pointer-events-none" />
    <input
      type="text"
      value={value}
      onChange={(e) => onChange(e.target.value)}
      placeholder={placeholder}
      autoFocus={autoFocus}
      className="w-full pl-8 pr-7 py-1.5 rounded-xl bg-veron-control border border-veron-border text-xs text-veron-text placeholder-veron-muted/60 focus:outline-none focus:border-accent/60 transition-colors"
    />
    {value && (
      <button
        type="button"
        onClick={() => onChange('')}
        title="Очистить"
        className="absolute right-2 top-1/2 -translate-y-1/2 p-0.5 text-veron-muted hover:text-veron-text transition-colors"
      >
        <X className="w-3 h-3" />
      </button>
    )}
  </div>
);
