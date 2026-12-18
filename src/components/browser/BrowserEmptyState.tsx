import React from 'react';
import { Compass, Layers, Loader2 } from 'lucide-react';
import { useI18n } from '../../i18n';

interface BrowserEmptyStateProps {
  onNavigate: (url: string) => void;
  onOpenExternal: () => void;
  agyHubTargetName?: string;
  isAgyHubLoading?: boolean;
  onOpenAgyHub?: () => void;
}

export const BrowserEmptyState: React.FC<BrowserEmptyStateProps> = ({
  onNavigate,
  onOpenExternal,
  agyHubTargetName,
  isAgyHubLoading = false,
  onOpenAgyHub,
}) => {
  const { t, interpolate } = useI18n();

  return (
    <div className="w-full h-full flex flex-col items-center justify-center p-6 text-center select-none rounded-b-2xl bg-gradient-to-b from-veron-card to-veron-bg">
      <div className="w-12 h-12 rounded-2xl bg-accent/10 border border-accent/25 flex items-center justify-center mb-3 shadow-inner">
        <Compass className="w-6 h-6 text-accent" />
      </div>
      <h3 className="text-sm font-semibold text-veron-text mb-1">{t.browser.title}</h3>
      <p className="text-xs text-veron-muted max-w-xs mb-6">
        {t.browser.nativeDesc}
      </p>
      <div className="grid grid-cols-2 gap-2.5 w-full max-w-sm">
        {onOpenAgyHub && agyHubTargetName && (
          <button
            type="button"
            disabled={isAgyHubLoading}
            onClick={onOpenAgyHub}
            className="col-span-2 p-3 rounded-xl bg-accent/10 hover:bg-accent/20 border border-accent/30 hover:border-accent/50 text-left transition-all flex items-center justify-between gap-2 shadow-card disabled:opacity-50"
          >
            <div className="flex flex-col gap-0.5 min-w-0">
              <span className="text-xs font-semibold text-accent">{t.browser.agyHub}</span>
              <span className="text-[10px] text-veron-muted truncate">
                {interpolate(t.browser.agyHubEmptyDesc, { target: agyHubTargetName })}
              </span>
            </div>
            {isAgyHubLoading ? (
              <Loader2 className="w-4 h-4 text-accent animate-spin shrink-0" />
            ) : (
              <Layers className="w-4 h-4 text-accent shrink-0" />
            )}
          </button>
        )}
        <button
          type="button"
          onClick={() => onNavigate('https://github.com')}
          className="p-3 rounded-xl bg-veron-control hover:bg-veron-controlHover border border-veron-border hover:border-accent/40 text-left transition-all flex flex-col gap-0.5 shadow-card"
        >
          <span className="text-xs font-medium text-veron-text">GitHub</span>
          <span className="text-[10px] text-veron-muted font-mono">github.com</span>
        </button>
        <button
          type="button"
          onClick={() => onNavigate('https://www.myip.com')}
          className="p-3 rounded-xl bg-veron-control hover:bg-veron-controlHover border border-veron-border hover:border-accent/40 text-left transition-all flex flex-col gap-0.5 shadow-card"
        >
          <span className="text-xs font-medium text-veron-text">{t.browser.checkIp}</span>
          <span className="text-[10px] text-veron-muted font-mono">myip.com</span>
        </button>
        <button
          type="button"
          onClick={() => onNavigate('https://icanhazip.com')}
          className="p-3 rounded-xl bg-veron-control hover:bg-veron-controlHover border border-veron-border hover:border-accent/40 text-left transition-all flex flex-col gap-0.5 shadow-card"
        >
          <span className="text-xs font-medium text-veron-text">{t.browser.quickIp}</span>
          <span className="text-[10px] text-veron-muted font-mono">icanhazip.com</span>
        </button>
        <button
          type="button"
          onClick={onOpenExternal}
          className="p-3 rounded-xl bg-accent/10 hover:bg-accent/20 border border-accent/30 hover:border-accent/50 text-left transition-all flex flex-col gap-0.5 shadow-card"
        >
          <span className="text-xs font-medium text-accent">{t.browser.nativeChromium}</span>
          <span className="text-[10px] text-veron-muted">Edge / Chrome</span>
        </button>
      </div>
    </div>
  );
};
