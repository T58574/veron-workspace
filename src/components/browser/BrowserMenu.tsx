import React from 'react';
import {
  ArrowLeft,
  ChevronRight,
  ExternalLink,
  Laptop,
  Minus,
  Plus,
  RotateCcw,
  Server,
  Settings,
} from 'lucide-react';
import { RemoteServer } from '../../types';
import { useI18n } from '../../i18n';

interface BrowserMenuProps {
  isOpen: boolean;
  subView: 'main' | 'proxy';
  onClose: () => void;
  setSubView: (view: 'main' | 'proxy') => void;
  onOpenSearch: () => void;
  zoomLevel: number;
  onZoomIn: () => void;
  onZoomOut: () => void;
  onZoomReset: () => void;
  isDeviceMode: boolean;
  onToggleDeviceMode: () => void;
  onPrint: () => void;
  onOpenDownloads: () => void;
  onClearBrowsingData: () => void;
  onOpenSettings?: (tab?: string) => void;
  activeServer?: RemoteServer;
  activeTabServerId: string | null;
  servers: RemoteServer[];
  onSelectProfile: (sid: string | null) => void;
  onOpenExternal: () => void;
  onToast?: (msg: string) => void;
}

export const BrowserMenu: React.FC<BrowserMenuProps> = ({
  isOpen,
  subView,
  onClose,
  setSubView,
  onOpenSearch,
  zoomLevel,
  onZoomIn,
  onZoomOut,
  onZoomReset,
  isDeviceMode,
  onToggleDeviceMode,
  onPrint,
  onOpenDownloads,
  onClearBrowsingData,
  onOpenSettings,
  activeServer,
  activeTabServerId,
  servers,
  onSelectProfile,
  onOpenExternal,
  onToast,
}) => {
  const { t } = useI18n();

  if (!isOpen) return null;

  return (
    <div
      role="menu"
      aria-label={t.browser.menuLabel}
      className="absolute top-full right-0 mt-2 w-64 bg-veron-elevated text-veron-text border border-veron-borderStrong rounded-2xl shadow-pop py-1.5 z-50 text-xs select-none backdrop-blur-xl animate-fade-in font-sans"
    >
      {subView === 'main' ? (
        <>
          <button
            type="button"
            role="menuitem"
            onClick={() => {
              onOpenSearch();
              onClose();
            }}
            className="w-full text-left px-3.5 py-2 hover:bg-veron-controlHover flex items-center justify-between transition-colors"
          >
            <span>{t.browser.findOnPage}</span>
            <span className="text-[10px] text-veron-muted font-mono">Ctrl+F</span>
          </button>

          <button
            type="button"
            role="menuitem"
            onClick={onPrint}
            className="w-full text-left px-3.5 py-2 hover:bg-veron-controlHover flex items-center justify-between transition-colors"
          >
            <span>{t.browser.print}</span>
            <span className="text-[10px] text-veron-muted font-mono">Ctrl+P</span>
          </button>

          {/* Масштаб: [-] 100% [+] [↺] */}
          <div role="group" aria-label={t.browser.zoom} className="px-3.5 py-1.5 flex items-center justify-between hover:bg-veron-hover transition-colors">
            <span>{t.browser.zoom}</span>
            <div className="flex items-center gap-1.5 bg-veron-bg border border-veron-border rounded-lg px-1.5 py-0.5">
              <button
                type="button"
                role="menuitem"
                onClick={onZoomOut}
                title={t.browser.zoomOut}
                aria-label={t.browser.zoomOut}
                className="p-1 rounded hover:bg-veron-controlHover text-veron-text hover:text-veron-text transition-colors"
              >
                <Minus className="w-3 h-3" />
              </button>
              <span className="text-[11px] font-mono min-w-[36px] text-center text-veron-text">
                {zoomLevel}%
              </span>
              <button
                type="button"
                role="menuitem"
                onClick={onZoomIn}
                title={t.browser.zoomIn}
                aria-label={t.browser.zoomIn}
                className="p-1 rounded hover:bg-veron-controlHover text-veron-text hover:text-veron-text transition-colors"
              >
                <Plus className="w-3 h-3" />
              </button>
              <button
                type="button"
                role="menuitem"
                onClick={onZoomReset}
                title={t.browser.zoomReset}
                aria-label={t.browser.zoomReset}
                className="p-1 rounded hover:bg-veron-controlHover text-veron-muted hover:text-veron-text transition-colors ml-0.5 border-l border-veron-border pl-1"
              >
                <RotateCcw className="w-3 h-3" />
              </button>
            </div>
          </div>

          <button
            type="button"
            role="menuitem"
            onClick={() => {
              onToggleDeviceMode();
              onClose();
              onToast?.(isDeviceMode ? t.browser.desktopMode : t.browser.devicePanel);
            }}
            className="w-full text-left px-3.5 py-2 hover:bg-veron-controlHover flex items-center justify-between transition-colors"
          >
            <span>{t.browser.devicePanelShort}</span>
            <ChevronRight className="w-3.5 h-3.5 text-veron-muted" />
          </button>

          <button
            type="button"
            role="menuitem"
            onClick={onOpenDownloads}
            className="w-full text-left px-3.5 py-2 hover:bg-veron-controlHover flex items-center justify-between transition-colors"
          >
            <span>{t.browser.downloads}</span>
            <span className="text-[10px] text-veron-muted font-mono">Ctrl+J</span>
          </button>

          <button
            type="button"
            role="menuitem"
            onClick={onClearBrowsingData}
            className="w-full text-left px-3.5 py-2 hover:bg-veron-controlHover text-veron-warning flex items-center justify-between transition-colors"
          >
            <span>{t.browser.clearBrowsingData}</span>
          </button>

          <div className="my-1 border-b border-veron-border" />

          <button
            type="button"
            role="menuitem"
            onClick={() => setSubView('proxy')}
            className="w-full text-left px-3.5 py-2 hover:bg-veron-controlHover flex items-center justify-between transition-colors text-veron-text"
          >
            <div className="flex items-center gap-2">
              <Server className="w-3.5 h-3.5 text-veron-muted" />
              <span>{t.browser.routing}</span>
            </div>
            <div className="flex items-center gap-1 text-[11px] text-veron-muted">
              <span>{activeServer ? activeServer.name : t.browser.local}</span>
              <ChevronRight className="w-3.5 h-3.5 text-veron-muted" />
            </div>
          </button>

          <button
            type="button"
            role="menuitem"
            onClick={() => {
              onClose();
              onOpenSettings?.('browser');
            }}
            className="w-full text-left px-3.5 py-2 hover:bg-veron-controlHover flex items-center justify-between transition-colors text-veron-text"
          >
            <div className="flex items-center gap-2">
              <Settings className="w-3.5 h-3.5 text-veron-muted" />
              <span>{t.browser.settings}</span>
            </div>
            <ChevronRight className="w-3.5 h-3.5 text-veron-muted" />
          </button>
        </>
      ) : (
        <div className="p-1">
          <button
            type="button"
            role="menuitem"
            onClick={() => setSubView('main')}
            className="w-full text-left px-2.5 py-1.5 mb-1 text-xs text-accent flex items-center gap-1.5 hover:bg-veron-hover rounded-xl transition-colors font-medium"
          >
            <ArrowLeft className="w-3 h-3" />
            <span>{t.browser.backToMenu}</span>
          </button>
          <div className="px-2.5 py-1 text-[10px] uppercase tracking-wider font-semibold text-veron-muted border-b border-veron-border mb-1">
            {t.browser.trafficRouting}
          </div>
          <button
            type="button"
            role="menuitem"
            onClick={() => onSelectProfile(null)}
            className={`w-full text-left px-2.5 py-2 rounded-xl flex items-center gap-2.5 text-xs transition-colors ${
              activeTabServerId === null
                ? 'bg-accent/20 text-accent font-semibold border border-accent/30'
                : 'text-veron-text hover:bg-veron-controlHover'
            }`}
          >
            <Laptop className="w-3.5 h-3.5 text-veron-muted" />
            <div className="flex flex-col min-w-0">
              <span className="truncate">{t.browser.profileLocal}</span>
              <span className="text-[10px] text-veron-muted">{t.browser.directInternet}</span>
            </div>
          </button>
          {servers.map((srv) => (
            <button
              key={srv.id}
              type="button"
              role="menuitem"
              onClick={() => onSelectProfile(srv.id)}
              className={`w-full text-left px-2.5 py-2 mt-1 rounded-xl flex items-center gap-2.5 text-xs transition-colors ${
                activeTabServerId === srv.id
                  ? 'bg-accent/20 text-accent font-semibold border border-accent/30'
                  : 'text-veron-text hover:bg-veron-controlHover'
              }`}
            >
              <Server className="w-3.5 h-3.5 text-accent" />
              <div className="flex flex-col min-w-0">
                <span className="truncate font-medium">{srv.name}</span>
                <span className="text-[10px] text-veron-muted font-mono truncate">
                  SSH SOCKS5: {srv.host}
                </span>
              </div>
            </button>
          ))}

          <div className="my-1.5 border-b border-veron-border" />

          <button
            type="button"
            role="menuitem"
            onClick={onOpenExternal}
            className="w-full text-left px-2.5 py-2 rounded-xl flex items-center gap-2 text-xs text-accent hover:bg-accent/10 transition-colors"
          >
            <ExternalLink className="w-3.5 h-3.5" />
            <span>{t.browser.openExternal}</span>
          </button>
        </div>
      )}
    </div>
  );
};
