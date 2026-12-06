import React, { useRef } from 'react';
import { Maximize2, Minimize2, PanelRightClose, Plus, X } from 'lucide-react';
import { BrowserTab } from './types';
import { TabFavicon } from './TabFavicon';
import { getDomainFromUrl } from './utils';
import { useI18n } from '../../i18n';

interface BrowserTabsBarProps {
  tabs: BrowserTab[];
  activeTabId: string;
  onSelectTab: (id: string) => void;
  onCloseTab: (id: string, e: React.MouseEvent) => void;
  onNewTab: () => void;
  isFullscreen: boolean;
  onToggleFullscreen: () => void;
  onClose: () => void;
}

export const BrowserTabsBar: React.FC<BrowserTabsBarProps> = ({
  tabs,
  activeTabId,
  onSelectTab,
  onCloseTab,
  onNewTab,
  isFullscreen,
  onToggleFullscreen,
  onClose,
}) => {
  const { t } = useI18n();
  const tabRefs = useRef<Array<HTMLDivElement | null>>([]);

  /** Roving-tabindex keyboard navigation, as expected from a tablist. */
  const handleTabKeyDown = (e: React.KeyboardEvent, index: number) => {
    let nextIndex: number | null = null;

    if (e.key === 'ArrowRight') nextIndex = (index + 1) % tabs.length;
    else if (e.key === 'ArrowLeft') nextIndex = (index - 1 + tabs.length) % tabs.length;
    else if (e.key === 'Home') nextIndex = 0;
    else if (e.key === 'End') nextIndex = tabs.length - 1;

    if (nextIndex === null) return;
    e.preventDefault();

    const target = tabs[nextIndex];
    if (!target) return;
    onSelectTab(target.id);
    tabRefs.current[nextIndex]?.focus();
  };

  return (
    <div className="h-9 px-2 flex items-center justify-between gap-1 select-none border-b border-veron-border bg-veron-sidebar shrink-0 z-30">
      <div
        role="tablist"
        aria-label={t.browser.tabsLabel}
        className="flex items-center gap-1 min-w-0 flex-1 overflow-x-auto no-scrollbar py-0.5"
      >
        {tabs.map((tab, index) => {
          const isActive = tab.id === activeTabId;
          return (
            <div
              key={tab.id}
              ref={(el) => { tabRefs.current[index] = el; }}
              role="tab"
              aria-selected={isActive}
              tabIndex={isActive ? 0 : -1}
              onClick={() => onSelectTab(tab.id)}
              onKeyDown={(e) => handleTabKeyDown(e, index)}
              className={`group relative flex items-center gap-2 h-7.5 px-3 rounded-xl text-xs font-medium cursor-pointer transition-all max-w-[220px] shrink-0 border outline-none focus-visible:ring-1 focus-visible:ring-accent/70 ${
                isActive
                  ? 'bg-veron-elevated text-veron-text border-veron-border shadow-sm'
                  : 'text-veron-muted hover:text-veron-text hover:bg-veron-hover border-transparent'
              }`}
            >
              <TabFavicon url={tab.url} />
              <span className="truncate flex-1">
                {tab.title || getDomainFromUrl(tab.url) || t.browser.newTab}
              </span>
              <button
                type="button"
                onClick={(e) => onCloseTab(tab.id, e)}
                title={t.browser.closeTab}
                aria-label={t.browser.closeTab}
                className={`p-0.5 rounded hover:bg-veron-controlHover hover:text-veron-text transition-colors ${
                  isActive ? 'opacity-70 hover:opacity-100' : 'opacity-0 group-hover:opacity-100'
                }`}
              >
                <X className="w-3 h-3" />
              </button>
            </div>
          );
        })}

        <button
          type="button"
          onClick={onNewTab}
          title={t.browser.newTab}
          aria-label={t.browser.newTab}
          className="p-1.5 rounded-lg text-veron-muted hover:text-veron-text hover:bg-veron-controlHover transition-colors shrink-0"
        >
          <Plus className="w-3.5 h-3.5" />
        </button>
      </div>

      {/* Right Tab Controls: Fullscreen & Close Side Panel */}
      <div className="flex items-center gap-1 shrink-0 ml-1">
        <button
          type="button"
          onClick={onToggleFullscreen}
          title={isFullscreen ? t.browser.exitFullscreen : t.browser.enterFullscreen}
          aria-label={isFullscreen ? t.browser.exitFullscreen : t.browser.enterFullscreen}
          aria-pressed={isFullscreen}
          className="p-1.5 rounded-lg text-veron-muted hover:text-veron-text hover:bg-veron-controlHover transition-colors"
        >
          {isFullscreen ? (
            <Minimize2 className="w-3.5 h-3.5" />
          ) : (
            <Maximize2 className="w-3.5 h-3.5" />
          )}
        </button>
        <button
          type="button"
          onClick={onClose}
          title={`${t.browser.closePane} (Ctrl+Shift+B)`}
          aria-label={t.browser.closePane}
          className="p-1.5 rounded-lg text-veron-muted hover:text-veron-text hover:bg-veron-controlHover transition-colors"
        >
          <PanelRightClose className="w-4 h-4" />
        </button>
      </div>
    </div>
  );
};
