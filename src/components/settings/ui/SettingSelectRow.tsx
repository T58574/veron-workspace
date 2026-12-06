import React from 'react';
import { ChevronDown } from 'lucide-react';

export interface SelectOption {
  value: string;
  label: string;
}

interface SettingSelectRowProps {
  label: string;
  description: string;
  value: string;
  onChange: (value: string) => void;
  options: SelectOption[];
}

export const SettingSelectRow: React.FC<SettingSelectRowProps> = ({
  label,
  description,
  value,
  onChange,
  options,
}) => {
  return (
    <div className="p-4 sm:p-5 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
      <div className="min-w-0 pr-2">
        <div className="text-sm font-medium text-veron-text">{label}</div>
        <div className="text-xs text-veron-muted mt-0.5 leading-relaxed">{description}</div>
      </div>
      <div className="shrink-0">
        <div className="relative inline-flex items-center">
          <select
            value={value}
            onChange={(e) => onChange(e.target.value)}
            className="appearance-none bg-veron-elevated hover:bg-veron-controlHover border border-veron-border rounded-xl pl-3.5 pr-8 py-1.5 text-xs text-veron-text font-medium cursor-pointer focus:outline-none focus:border-accent transition-colors"
          >
            {options.map((opt) => (
              <option key={opt.value} value={opt.value} className="bg-veron-card text-veron-text">
                {opt.label}
              </option>
            ))}
          </select>
          <ChevronDown className="w-3.5 h-3.5 text-veron-muted absolute right-2.5 pointer-events-none" />
        </div>
      </div>
    </div>
  );
};
