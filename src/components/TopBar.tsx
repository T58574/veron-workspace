import React, { useState } from 'react';
import { ArrowLeft, FolderSync, Server } from 'lucide-react';
import { useI18n } from '../i18n';
import { ServerDropdown } from './ServerDropdown';
import { TopBarQuotaPill } from './TopBarQuotaPill';
import { VeronWordmark } from './VeronWordmark';
import { WindowControls, WindowDragArea } from './ui/WindowControls';
import { SessionInfo } from '../types';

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
  activeSession?: SessionInfo;
  activeSessionCwd?: string;
  pinnedConversationId?: string | null;
  onSelectConversation?: (conversationId: string | null) => void;
  fallbackQuotaServerId?: string | null;
  isAntigravityWorkspace?: boolean;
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
  activeSession,
  activeSessionCwd,
  pinnedConversationId,
  onSelectConversation,
  fallbackQuotaServerId,
  isAntigravityWorkspace = false,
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
    <header className="h-10 px-3.5 flex items-center justify-between border-b border-veron-border bg-veron-sidebar text-veron-text select-none z-20 w-full shrink-0">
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
          <div className="flex items-center pl-0.5 text-veron-text opacity-90">
            <VeronWordmark className="h-[13px] w-auto" />
          </div>
        )}
      </div>

      {/* Native frameless window drag region */}
      <WindowDragArea />

      {/* Right: AGY Telemetry Pill + Essential Tools + Window Controls */}
      <div className="flex items-center gap-1.5">
        {!isSettingsView && (
          <TopBarQuotaPill
            serverId={activeSession?.server_id ?? null}
            cwd={activeSessionCwd ?? activeSession?.cwd ?? null}
            title={activeSession?.name ?? null}
            conversationId={pinnedConversationId ?? null}
            fallbackQuotaServerId={fallbackQuotaServerId ?? null}
            enabled={Boolean(
              activeSession?.server_id ||
                fallbackQuotaServerId ||
                isAntigravityWorkspace ||
                (activeSession?.active_process &&
                  /agy|antigravity|gemini|claude|codex/i.test(activeSession.active_process))
            )}
            onSelectConversation={onSelectConversation}
          />
        )}

        {onOpenFileTransfer && (
          <button
            type="button"
            onClick={onOpenFileTransfer}
            title={t.topbar.fileTransfer}
            className="h-7 px-2.5 rounded-lg flex items-center gap-1.5 text-xs font-medium text-veron-muted hover:text-veron-text hover:bg-veron-control transition-all press-scale"
          >
            <FolderSync className="w-3.5 h-3.5" />
            <span>{t.topbar.fileTransfer}</span>
          </button>
        )}

        <div className="relative">
          <button
            type="button"
            onClick={handleToggleServers}
            title={t.topbar.servers}
            className={`h-7 px-2.5 rounded-lg flex items-center gap-1.5 text-xs font-medium transition-all press-scale ${
              isServerDropdownOpen
                ? 'bg-accent/20 text-accent font-semibold border border-accent/40 shadow-sm'
                : 'text-veron-muted hover:text-veron-text hover:bg-veron-control'
            }`}
          >
            <Server className="w-3.5 h-3.5" />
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
