import React from 'react';
import { BackButton } from './BackButton';

/**
 * Shared sidebar frame for the split-view pages (Settings).
 *
 * Guarantees identical width, background, header rhythm and scrollbar
 * treatment across every page that uses a left navigation column.
 */
export interface SidePanelProps {
  title?: string;
  onBack?: () => void;
  backLabel?: string;
  /** Optional search field rendered right under the header. */
  search?: React.ReactNode;
  /** Navigation / list content. */
  children: React.ReactNode;
  /** Pinned to the bottom of the panel. */
  footer?: React.ReactNode;
  className?: string;
}

export const SidePanel: React.FC<SidePanelProps> = ({
  title,
  onBack,
  backLabel = 'Назад',
  search,
  children,
  footer,
  className = '',
}) => (
  <aside
    className={`w-64 md:w-72 border-r border-veron-border bg-veron-sidebar flex flex-col shrink-0 min-h-0 overflow-hidden ${className}`}
  >
    {(title || onBack) && (
      <div className="pt-4 px-4 pb-2 flex items-center justify-between gap-2 shrink-0">
        {title && (
          <h1 className="text-base font-semibold text-veron-text tracking-tight truncate">{title}</h1>
        )}
        {onBack && <BackButton onClick={onBack} label={backLabel} />}
      </div>
    )}

    {search && <div className="px-3 pt-3 pb-2 shrink-0">{search}</div>}

    <div className="flex-1 min-h-0 overflow-y-auto custom-scrollbar">{children}</div>

    {footer && (
      <div className="p-3 border-t border-veron-borderSubtle shrink-0">{footer}</div>
    )}
  </aside>
);
