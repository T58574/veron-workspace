import React from 'react';

/**
 * Brand empty state — used by every view that can legitimately have no data.
 *
 * Keeps the icon tile, headline and supporting copy visually identical across
 * the gallery, the scheduler and the browser pane.
 */
export interface EmptyStateProps {
  icon: React.ReactNode;
  title: string;
  description?: React.ReactNode;
  action?: React.ReactNode;
  className?: string;
}

export const EmptyState: React.FC<EmptyStateProps> = ({
  icon,
  title,
  description,
  action,
  className = '',
}) => (
  <div className={`flex flex-col items-center justify-center text-center px-6 py-12 ${className}`}>
    <div className="w-16 h-16 rounded-2xl bg-veron-card border border-veron-border flex items-center justify-center text-veron-muted mb-4">
      {icon}
    </div>
    <h3 className="text-sm font-semibold text-veron-text mb-1">{title}</h3>
    {description && (
      <p className="text-xs text-veron-muted max-w-sm leading-relaxed">{description}</p>
    )}
    {action && <div className="mt-4">{action}</div>}
  </div>
);
