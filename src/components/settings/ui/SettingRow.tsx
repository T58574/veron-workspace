import React from 'react';

interface SettingRowProps {
  label: string;
  description?: string;
  children: React.ReactNode;
  className?: string;
}

export const SettingRow: React.FC<SettingRowProps> = ({
  label,
  description,
  children,
  className = '',
}) => {
  return (
    <div
      className={`flex flex-col sm:flex-row sm:items-center justify-between gap-3 py-3.5 border-b border-veron-borderSubtle last:border-b-0 ${className}`}
    >
      <div className="min-w-0 pr-2">
        <div className="text-sm font-medium text-veron-text">{label}</div>
        {description && (
          <div className="text-xs text-veron-muted mt-0.5 leading-relaxed">{description}</div>
        )}
      </div>
      <div className="shrink-0 flex items-center">{children}</div>
    </div>
  );
};
