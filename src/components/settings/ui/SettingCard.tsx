import React from 'react';

interface SettingCardProps {
  icon?: React.ReactNode;
  title?: string;
  description?: string;
  badge?: React.ReactNode;
  children: React.ReactNode;
  className?: string;
}

export const SettingCard: React.FC<SettingCardProps> = ({
  icon,
  title,
  description,
  badge,
  children,
  className = '',
}) => {
  return (
    <div
      className={`rounded-2xl bg-veron-card border border-veron-border p-5 shadow-sm transition-all duration-200 ${className}`}
    >
      {(icon || title || description || badge) && (
        <div className="flex items-start justify-between gap-4 mb-4">
          <div className="flex items-start gap-3.5">
            {icon && (
              <div className="p-2 rounded-xl bg-veron-control text-veron-text shrink-0 mt-0.5 border border-veron-borderSubtle">
                {icon}
              </div>
            )}
            <div>
              <div className="flex items-center gap-2">
                {title && (
                  <h3 className="text-sm font-semibold text-veron-text tracking-tight">
                    {title}
                  </h3>
                )}
                {badge}
              </div>
              {description && (
                <p className="text-xs text-veron-muted mt-0.5 leading-relaxed">
                  {description}
                </p>
              )}
            </div>
          </div>
        </div>
      )}
      <div>{children}</div>
    </div>
  );
};
