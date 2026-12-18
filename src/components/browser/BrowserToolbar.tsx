import React from 'react';
import {
  ArrowLeft,
  ArrowRight,
  Check,
  Copy,
  Globe,
  Layers,
  Loader2,
  Lock,
  MoreHorizontal,
  RotateCw,
  Scan,
  Sparkles,
  Square,
} from 'lucide-react';
import { useI18n } from '../../i18n';

interface BrowserToolbarProps {
  canGoBack: boolean;
  canGoForward: boolean;
  isLoading: boolean;
  onBack: () => void;
  onForward: () => void;
  onReload: () => void;
  onAnnotate: () => void;
  /** Whether the page may be attached to the agent at all. */
  canAnnotate?: boolean;
  isHttps: boolean;
  isEditingUrl: boolean;
  setIsEditingUrl: (val: boolean) => void;
  inputUrl: string;
  setInputUrl: (val: string) => void;
  onKeyDown: (e: React.KeyboardEvent<HTMLInputElement>) => void;
  activeTabUrl: string;
  /** What the address bar shows: the domain, or the whole URL. */
  displayUrl: string;
  isCopied: boolean;
  onCopy: () => void;
  onAgentShare: () => void;
  /** Shows the dedicated AGY Hub launcher button when an SSH server is configured. */
  canOpenAgyHub?: boolean;
  agyHubTargetName?: string;
  isAgyHubLoading?: boolean;
  isAgyHubRunning?: boolean;
  onOpenAgyHub?: () => void;
  onStopAgyHub?: () => void;
  isMenuOpen: boolean;
  onToggleMenu: () => void;
  menuRef: React.RefObject<HTMLDivElement | null>;
  inputRef: React.RefObject<HTMLInputElement | null>;
  children?: React.ReactNode;
}

export const BrowserToolbar: React.FC<BrowserToolbarProps> = ({
  canGoBack,
  canGoForward,
  isLoading,
  onBack,
  onForward,
  onReload,
  onAnnotate,
  canAnnotate = true,
  isHttps,
  isEditingUrl,
  setIsEditingUrl,
  inputUrl,
  setInputUrl,
  onKeyDown,
  activeTabUrl,
  displayUrl,
  isCopied,
  onCopy,
  onAgentShare,
  canOpenAgyHub = false,
  agyHubTargetName = '',
  isAgyHubLoading = false,
  isAgyHubRunning = false,
  onOpenAgyHub,
  onStopAgyHub,
  isMenuOpen,
  onToggleMenu,
  menuRef,
  inputRef,
  children,
}) => {
  const { t } = useI18n();

  return (
    <div className="h-10 px-3 flex items-center justify-between gap-2 select-none border-b border-veron-border bg-veron-cardHeader shrink-0 z-30">
      {/* Navigation Buttons: Back, Forward, Reload */}
      <div className="flex items-center gap-0.5 shrink-0">
        <button
          type="button"
          onClick={onBack}
          disabled={!canGoBack}
          title={t.browser.back}
          aria-label={t.browser.back}
          className="p-1.5 rounded-lg text-veron-muted hover:text-veron-text hover:bg-veron-controlHover disabled:opacity-20 disabled:pointer-events-none transition-colors"
        >
          <ArrowLeft className="w-4 h-4" />
        </button>
        <button
          type="button"
          onClick={onForward}
          disabled={!canGoForward}
          title={t.browser.forward}
          aria-label={t.browser.forward}
          className="p-1.5 rounded-lg text-veron-muted hover:text-veron-text hover:bg-veron-controlHover disabled:opacity-20 disabled:pointer-events-none transition-colors"
        >
          <ArrowRight className="w-4 h-4" />
        </button>
        <button
          type="button"
          onClick={onReload}
          title={t.browser.reload}
          aria-label={t.browser.reload}
          className="p-1.5 rounded-lg text-veron-muted hover:text-veron-text hover:bg-veron-controlHover transition-colors"
        >
          <RotateCw className={`w-4 h-4 ${isLoading ? 'animate-spin text-accent' : ''}`} />
        </button>
      </div>

      {/* Annotate Button with Focus / Scan Icon */}
      {canAnnotate && (
        <button
          type="button"
          onClick={onAnnotate}
          title={t.browser.annotatePage}
          aria-label={t.browser.annotatePage}
          className="flex items-center gap-1.5 h-7.5 px-3 rounded-full bg-veron-control hover:bg-veron-controlHover border border-veron-border hover:border-veron-borderStrong text-xs font-medium text-veron-text transition-all shrink-0 active:scale-95 shadow-sm"
        >
          <Scan className="w-3.5 h-3.5 text-veron-text" />
          <span>{t.browser.annotate}</span>
        </button>
      )}

      {/* Omnibox Address Pill */}
      <div className="flex-1 flex items-center justify-center min-w-0 max-w-xl mx-1">
        <div
          onClick={() => {
            if (!isEditingUrl) {
              setIsEditingUrl(true);
              setTimeout(() => inputRef.current?.focus(), 10);
            }
          }}
          className="w-full h-7.5 px-3 bg-veron-elevated hover:bg-veron-controlHover focus-within:bg-veron-elevated border border-veron-border focus-within:border-accent/60 rounded-full flex items-center gap-2 transition-all shadow-inner cursor-text"
        >
          {isHttps ? (
            <Lock className="w-3.5 h-3.5 text-veron-success shrink-0" />
          ) : (
            <Globe className="w-3.5 h-3.5 text-veron-muted shrink-0" />
          )}

          {isEditingUrl ? (
            <input
              ref={inputRef}
              type="text"
              value={inputUrl}
              onChange={(e) => setInputUrl(e.target.value)}
              onKeyDown={onKeyDown}
              onBlur={() => {
                setIsEditingUrl(false);
                setInputUrl(activeTabUrl);
              }}
              autoFocus
              onFocus={(e) => e.target.select()}
              placeholder={t.browser.urlPlaceholder}
              className="w-full bg-transparent border-none text-xs text-veron-text placeholder-veron-faint font-sans focus:outline-none min-w-0"
            />
          ) : (
            <div className="flex-1 text-center truncate text-xs font-medium text-veron-text select-none">
              {displayUrl || t.browser.newTab}
            </div>
          )}

          {activeTabUrl && (
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onCopy();
              }}
              title={t.browser.copyUrl}
                aria-label={t.browser.copyUrl}
              className="text-veron-muted hover:text-veron-text p-1 rounded-full transition-colors shrink-0"
            >
              {isCopied ? (
                <Check className="w-3.5 h-3.5 text-accent" />
              ) : (
                <Copy className="w-3.5 h-3.5" />
              )}
            </button>
          )}
        </div>
      </div>

      {/* Right Actions: AGY Hub, Sparkles / Bot & More Menu */}
      <div className="flex items-center gap-1 shrink-0 relative">
        {canOpenAgyHub && onOpenAgyHub && (
          <div className="flex items-center rounded-full bg-veron-control border border-veron-border overflow-hidden shrink-0 shadow-sm">
            <button
              type="button"
              disabled={isAgyHubLoading}
              onClick={onOpenAgyHub}
              title={t.browser.agyHubOpenTitle.replace('{target}', agyHubTargetName)}
              aria-label={t.browser.agyHub}
              className="flex items-center gap-1.5 h-7 px-2.5 text-xs font-medium text-veron-text hover:bg-veron-controlHover disabled:opacity-50 transition-colors"
            >
              {isAgyHubLoading ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin text-accent" />
              ) : (
                <Layers className={`w-3.5 h-3.5 ${isAgyHubRunning ? 'text-accent' : 'text-veron-muted'}`} />
              )}
              <span>{t.browser.agyHub}</span>
              {isAgyHubRunning && !isAgyHubLoading && (
                <span className="w-1.5 h-1.5 rounded-full bg-veron-success" />
              )}
            </button>
            {isAgyHubRunning && onStopAgyHub && (
              <button
                type="button"
                disabled={isAgyHubLoading}
                onClick={onStopAgyHub}
                title={t.browser.agyHubStop}
                aria-label={t.browser.agyHubStop}
                className="h-7 px-1.5 border-l border-veron-border text-veron-muted hover:text-veron-danger hover:bg-veron-controlHover disabled:opacity-40 transition-colors"
              >
                <Square className="w-2.5 h-2.5 fill-current" />
              </button>
            )}
          </div>
        )}

        <button
          type="button"
          onClick={onAgentShare}
          title={t.browser.shareWithAgent}
            aria-label={t.browser.shareWithAgent}
          className="p-1.5 rounded-full text-veron-muted hover:text-accent hover:bg-veron-controlHover transition-colors"
        >
          <Sparkles className="w-4 h-4" />
        </button>

        <div ref={menuRef} className="relative">
          <button
            type="button"
            onClick={onToggleMenu}
            title={t.browser.settings}
            aria-label={t.browser.settings}
            className={`p-1.5 rounded-full transition-colors ${
              isMenuOpen
                ? 'bg-veron-controlHover text-veron-text shadow-sm'
                : 'text-veron-muted hover:text-veron-text hover:bg-veron-controlHover'
            }`}
          >
            <MoreHorizontal className="w-4 h-4" />
          </button>

          {children}
        </div>
      </div>
    </div>
  );
};
