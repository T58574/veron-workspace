import React from 'react';
import { WindowControls, WindowDragArea } from './WindowControls';

/**
 * Brand page header — icon tile + title + optional badge + subtitle + actions.
 *
 * Used by every full-screen view so the "identity strip" of the app always
 * reads the same way, no matter which tab is open.
 */
export interface PageHeaderProps {
  icon?: React.ReactNode;
  title: string;
  subtitle?: React.ReactNode;
  badge?: React.ReactNode;
  /** Rendered on the right-hand side (toolbar actions). */
  actions?: React.ReactNode;
  /** Rendered before the icon/title block (e.g. a back button). */
  leading?: React.ReactNode;
  className?: string;
}

export const PageHeader: React.FC<PageHeaderProps> = ({
  icon,
  title,
  subtitle,
  badge,
  actions,
  leading,
  className = '',
}) => (
  <header
    className={`flex flex-wrap items-center justify-between gap-3 px-4 py-3 border-b border-veron-border bg-veron-sidebar shrink-0 ${className}`}
  >
    <div className="flex items-center gap-3 min-w-0">
      {leading}

      <div className="flex items-center gap-2.5 min-w-0">
        {icon && (
          <div className="w-8 h-8 rounded-xl bg-accent/15 border border-accent/25 flex items-center justify-center text-accent shrink-0">
            {icon}
          </div>
        )}
        <div className="min-w-0">
          <div className="flex items-center gap-2">
            <h1 className="text-base font-semibold text-veron-text tracking-tight truncate">
              {title}
            </h1>
            {badge}
          </div>
          {subtitle && (
            <p className="text-[11px] text-veron-muted truncate hidden sm:block">{subtitle}</p>
          )}
        </div>
      </div>
    </div>

    <WindowDragArea className="flex-1 min-w-6 self-stretch" />

    <div className="flex items-center gap-2 flex-wrap justify-end">
      {actions}
      <WindowControls showDivider={Boolean(actions)} />
    </div>
  </header>
);
