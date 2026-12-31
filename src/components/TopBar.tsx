import React, { useState } from 'react';
import { ArrowLeft, FolderSync, Server } from 'lucide-react';
import { useI18n } from '../i18n';
import { ServerDropdown } from './ServerDropdown';
import { VeronWordmark } from './VeronWordmark';
import { WindowControls, WindowDragArea } from './ui/WindowControls';

interface TopBarProps {
  onOpenFileTransfer?: () => void;
  onSessionConnected?: (sessionId: string) => void;
  onOpenBridgeSettings?: (serverId: string) => void;
  activeWorkspaceId?: string;
  isSettingsView?: boolean;
  onBackToTerminal?: () => void;
  isServerDropdownOpen?: boolean;
  onToggleServerDropdown?: () => void;
  onCloseServerDropdown?: () => void;
}

export const TopBar: React.FC<TopBarProps> = ({
  onOpenFileTransfer,
  onSessionConnected,
  onOpenBridgeSettings,
  activeWorkspaceId,
  isSettingsView = false,
  onBackToTerminal,
  isServerDropdownOpen: controlledIsServerDropdownOpen,
  onToggleServerDropdown,
  onCloseServerDropdown,
}) => {
  const { t } = useI18n();
  const [localIsServerDropdownOpen, setLocalIsServerDropdownOpen] = useState(false);
  const isServerDropdownOpen =
    controlledIsServerDropdownOpen !== undefined
      ? controlledIsServerDropdownOpen
      : localIsServerDropdownOpen;

  const handleToggleServers = () => {
    if (onToggleServerDropdown) {
      onToggleServerDropdown();
    } else {
      setLocalIsServerDropdownOpen((prev) => !prev);
    }
  };

  const handleCloseServers = () => {
    if (onCloseServerDropdown) {
      onCloseServerDropdown();
    } else {
      setLocalIsServerDropdownOpen(false);
    }
  };

  return (
    <header className="h-10 px-3.5 flex items-center justify-between border-b border-veron-borderSubtle bg-veron-sidebar text-veron-text select-none z-20 w-full shrink-0">
      {/* Left: Brand Wordmark (or Back button in settings) */}
      <div className="flex items-center gap-3">
        {isSettingsView ? (
          <button
            type="button"
            onClick={onBackToTerminal}
            title={t.topbar.backToTerminals}
            className="flex items-center gap-1.5 px-2.5 py-1 rounded-xl bg-accent/15 border border-accent/35 text-accent text-xs font-semibold hover:bg-accent/25 transition-all press-scale"
          >
            <ArrowLeft className="w-3.5 h-3.5" />
            <span>{t.topbar.backToTerminals}</span>
          </button>
        ) : (
          <div className="flex items-center pl-0.5 text-veron-text/90">
            <VeronWordmark className="h-[12px] w-auto" />
          </div>
        )}
      </div>

      {/* Native frameless window drag region */}
      <WindowDragArea />

      {/* Right: Essential Tools + Window Controls */}
      <div className="flex items-center gap-1">
        {onOpenFileTransfer && (
          <button
            type="button"
            onClick={onOpenFileTransfer}
            title={t.topbar.fileTransfer}
            className="h-7 px-2.5 rounded-lg flex items-center gap-1.5 text-xs font-medium text-veron-muted hover:text-veron-text hover:bg-veron-control border border-transparent hover:border-veron-borderSubtle transition-all press-scale cursor-pointer"
          >
            <FolderSync className="w-3.5 h-3.5 opacity-80" />
            <span>{t.topbar.fileTransfer}</span>
          </button>
        )}

        <div className="relative">
          <button
            type="button"
            onClick={handleToggleServers}
            title={t.topbar.servers}
            className={`h-7 px-2.5 rounded-lg flex items-center gap-1.5 text-xs font-medium border transition-all press-scale cursor-pointer ${
              isServerDropdownOpen
                ? 'bg-accent/15 text-accent font-semibold border-accent/35'
                : 'text-veron-muted hover:text-veron-text hover:bg-veron-control border-transparent hover:border-veron-borderSubtle'
            }`}
          >
            <Server className="w-3.5 h-3.5 opacity-80" />
            <span>{t.topbar.servers}</span>
          </button>

          {isServerDropdownOpen && (
            <ServerDropdown
              isOpen={isServerDropdownOpen}
              onClose={handleCloseServers}
              activeWorkspaceId={activeWorkspaceId || 'default'}
              onSessionConnected={(sessionId) => {
                handleCloseServers();
                onSessionConnected?.(sessionId);
              }}
              onOpenBridgeSettings={(serverId) => {
                handleCloseServers();
                onOpenBridgeSettings?.(serverId);
              }}
            />
          )}
        </div>

        <WindowControls />
      </div>
    </header>
  );
};
