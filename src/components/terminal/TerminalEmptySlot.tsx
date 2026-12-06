import React from 'react';
import { Globe, Plus, Terminal as TermIcon } from 'lucide-react';
import { AntigravityIcon } from '../AntigravityIcon';
import { useI18n } from '../../i18n';

interface TerminalEmptySlotProps {
  isAntigravity?: boolean;
  isDragOver?: boolean;
  onSplit: () => void;
  onOpenBrowser?: () => void;
}

export const TerminalEmptySlot: React.FC<TerminalEmptySlotProps> = ({
  isAntigravity = false,
  isDragOver = false,
  onSplit,
  onOpenBrowser,
}) => {
  const { t } = useI18n();

  return (
    <div
      className={`flex-1 flex flex-col items-center justify-center border border-dashed rounded-2xl m-1 p-6 transition-all duration-300 ease-apple ${
        isDragOver
          ? 'border-accent bg-accent/10 ring-2 ring-accent/60 scale-[0.99]'
          : 'border-veron-border hover:border-accent/40 text-veron-muted bg-veron-card/50 hover:bg-veron-card'
      }`}
    >
      {isAntigravity ? (
        <AntigravityIcon size={28} mode="accent" className="mb-2 opacity-50" />
      ) : (
        <TermIcon className="w-8 h-8 mb-2 opacity-30 text-accent" />
      )}
      <p className="text-xs font-medium text-veron-muted">
        {isAntigravity ? 'Empty AGY Slot' : 'Empty Slot'}
      </p>
      <div className="flex items-center gap-2 mt-3">
        <button
          type="button"
          onClick={onSplit}
          className="flex items-center gap-1.5 px-3 py-1.5 bg-veron-control hover:bg-veron-controlHover hover:text-accent text-xs text-veron-muted rounded-xl transition-all duration-200 ease-apple border border-veron-border press-scale"
        >
          {isAntigravity ? (
            <>
              <AntigravityIcon size={13} mode="gradient" />
              <span>Launch AGY</span>
            </>
          ) : (
            <>
              <Plus className="w-3.5 h-3.5" />
              <span>Launch Shell</span>
            </>
          )}
        </button>
        {onOpenBrowser && (
          <button
            type="button"
            onClick={onOpenBrowser}
            className="flex items-center gap-1.5 px-3 py-1.5 bg-veron-control hover:bg-veron-controlHover hover:text-accent text-xs text-veron-muted rounded-xl transition-all duration-200 ease-apple border border-veron-border press-scale"
          >
            <Globe className="w-3.5 h-3.5" />
            <span>{t.browser.newBrowserPane}</span>
          </button>
        )}
      </div>
    </div>
  );
};
