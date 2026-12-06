import React from 'react';

interface SettingToggleProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  label?: string;
  color?: 'blue' | 'accent';
}

export const SettingToggle: React.FC<SettingToggleProps> = ({
  checked,
  onChange,
  disabled = false,
  label,
  color = 'accent',
}) => {
  const activeBg = color === 'accent' ? 'bg-accent' : 'bg-emerald-500';

  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      disabled={disabled}
      onClick={() => !disabled && onChange(!checked)}
      className={`relative inline-flex h-6 w-11 shrink-0 cursor-pointer rounded-full border-2 border-transparent transition-colors duration-200 ease-apple focus:outline-none focus:ring-2 focus:ring-accent/40 ${
        checked ? activeBg : 'bg-veron-control hover:bg-veron-controlHover'
      } ${disabled ? 'opacity-40 cursor-not-allowed' : 'press-scale'}`}
    >
      {label && <span className="sr-only">{label}</span>}
      <span
        className={`pointer-events-none inline-block h-5 w-5 transform rounded-full bg-veron-text shadow-sm ring-0 transition duration-200 ease-apple ${
          checked ? 'translate-x-5' : 'translate-x-0'
        }`}
      />
    </button>
  );
};
