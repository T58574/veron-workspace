import React from 'react';
import { BrowserPane } from './BrowserPane';
import { useI18n } from '../i18n';

export interface BrowserSidePanelProps {
  isOpen: boolean;
  width: number;
  isResizing: boolean;
  onStartResize: (e: React.PointerEvent) => void;
  onResize: (delta: number) => void;
  url: string;
  serverId: string | null;
  onClose: () => void;
  onUpdateUrl: (url: string) => void;
  onUpdateServerId: (id: string | null) => void;
  isOccluded: boolean;
  activeSessionId: string | null;
  onOpenSettings: () => void;
  onToast: (msg: string) => void;
}

export const BrowserSidePanel: React.FC<BrowserSidePanelProps> = ({
  isOpen,
  width,
  isResizing,
  onStartResize,
  onResize,
  url,
  serverId,
  onClose,
  onUpdateUrl,
  onUpdateServerId,
  isOccluded,
  activeSessionId,
  onOpenSettings,
  onToast,
}) => {
  const { t } = useI18n();

  if (!isOpen) return null;

  return (
    <>
      {/* Draggable Divider matching PaneSplitter sleek style */}
      <div
        onPointerDown={onStartResize}
        onKeyDown={(e) => {
          // The panel sits on the right: ArrowLeft widens it, ArrowRight shrinks it.
          if (e.key === 'ArrowLeft') { e.preventDefault(); onResize(24); }
          else if (e.key === 'ArrowRight') { e.preventDefault(); onResize(-24); }
        }}
        tabIndex={0}
        role="separator"
        aria-orientation="vertical"
        aria-label={t.browser.dragToResize}
        aria-valuenow={Math.round(width)}
        aria-valuemin={320}
        aria-valuemax={Math.round(window.innerWidth * 0.85)}
        title={t.browser.dragToResize}
        className={`w-2.5 hover:w-3 cursor-col-resize select-none relative z-30 flex items-center justify-center self-stretch mx-0.5 group outline-none focus-visible:bg-accent/20 ${
          isResizing ? 'z-40' : ''
        }`}
      >
        <div
          className={`w-[1px] h-full transition-colors ${
            isResizing
              ? 'bg-accent shadow-accent'
              : 'bg-veron-border group-hover:bg-accent/70'
          }`}
        />
        <div
          className={`absolute w-1 h-7 rounded-full transition-all ${
            isResizing
              ? 'opacity-100 bg-accent shadow-accent scale-110'
              : 'opacity-0 group-hover:opacity-100 bg-accent shadow-accent'
          }`}
        />
      </div>

      {/* Side Panel Container */}
      <div
        style={{ width: `${width}px` }}
        className="flex-shrink-0 h-full min-w-[340px] max-w-[85vw] flex flex-col min-h-0 overflow-hidden p-1"
      >
        <BrowserPane
          url={url}
          serverId={serverId}
          onClose={onClose}
          onUpdateUrl={onUpdateUrl}
          onUpdateServerId={onUpdateServerId}
          onToast={onToast}
          isResizing={isResizing}
          isOccluded={isOccluded}
          activeSessionId={activeSessionId}
          onOpenSettings={onOpenSettings}
        />
      </div>
    </>
  );
};
