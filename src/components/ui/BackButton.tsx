import React from 'react';
import { ArrowLeft } from 'lucide-react';

/**
 * Unified "back to workspace" control.
 *
 * Every full-screen view (Settings, Captures) uses this exact
 * affordance so navigation always looks and behaves the same.
 */
export interface BackButtonProps {
  onClick: () => void;
  label: string;
  /** Renders the `Esc` shortcut hint next to the label. */
  showHint?: boolean;
  className?: string;
}

export const BackButton: React.FC<BackButtonProps> = ({
  onClick,
  label,
  showHint = true,
  className = '',
}) => (
  <button
    type="button"
    onClick={onClick}
    title={`${label} (Esc)`}
    className={`flex items-center gap-1.5 px-2.5 py-1 rounded-xl bg-veron-control hover:bg-veron-controlHover border border-veron-border text-veron-muted hover:text-veron-text text-xs font-medium transition-all press-scale shrink-0 ${className}`}
  >
    <ArrowLeft className="w-3.5 h-3.5" />
    <span className="text-[11px] font-medium hidden sm:inline">{label}</span>
    {showHint && (
      <kbd className="px-1.5 py-0.5 rounded bg-veron-elevated border border-veron-border text-[9px] font-mono text-veron-muted">
        Esc
      </kbd>
    )}
  </button>
);
