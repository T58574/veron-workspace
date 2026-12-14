import React, { useState } from 'react';
import {
  ArrowLeft,
  FolderSync,
  Server,
} from 'lucide-react';
import { LayoutMode, Workspace, SessionInfo } from '../types';
import { useI18n } from '../i18n';
import { ServerDropdown } from './ServerDropdown';
import { WorkspaceSwitcher } from './WorkspaceSwitcher';
import { WindowControls, WindowDragArea } from './ui/WindowControls';

/* Crisp layout icons matching exact terminal window split geometry */
const Layout1Icon: React.FC<{ className?: string }> = ({ className = 'w-3.5 h-3.5' }) => (
  <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
    <rect width="18" height="18" x="3" y="3" rx="2" />
  </svg>
);

const Layout2Icon: React.FC<{ className?: string }> = ({ className = 'w-3.5 h-3.5' }) => (
  <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
    <rect width="18" height="18" x="3" y="3" rx="2" />
    <path d="M12 3v18" />
  </svg>
);

const Layout3Icon: React.FC<{ className?: string }> = ({ className = 'w-3.5 h-3.5' }) => (
  <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
    <rect width="18" height="18" x="3" y="3" rx="2" />
    <path d="M12 3v18" />
    <path d="M12 12h9" />
  </svg>
);

const Layout4Icon: React.FC<{ className?: string }> = ({ className = 'w-3.5 h-3.5' }) => (
  <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
    <rect width="18" height="18" x="3" y="3" rx="2" />
    <path d="M3 12h18" />
    <path d="M12 3v18" />
  </svg>
);

const Layout5Icon: React.FC<{ className?: string }> = ({ className = 'w-3.5 h-3.5' }) => (
  <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
    <rect width="18" height="18" x="3" y="3" rx="2" />
    <path d="M3 12h18" />
    <path d="M12 3v9" />
    <path d="M9 12v9" />
    <path d="M15 12v9" />
  </svg>
);

const Layout6Icon: React.FC<{ className?: string }> = ({ className = 'w-3.5 h-3.5' }) => (
  <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
    <rect width="18" height="18" x="3" y="3" rx="2" />
    <path d="M3 12h18" />
    <path d="M9 3v18" />
    <path d="M15 3v18" />
  </svg>
);

interface TopBarProps {
  layoutMode: LayoutMode;
  onChangeLayout: (mode: LayoutMode) => void;
  onOpenFileTransfer?: () => void;
  onSessionConnected?: (sessionId: string) => void;
  onOpenBridgeSettings?: (serverId: string) => void;
  activeWorkspaceId?: string;
  isSettingsView?: boolean;
  onBackToTerminal?: () => void;
  slots?: (string | null)[];
  isServerDropdownOpen?: boolean;
  onToggleServerDropdown?: () => void;
  onCloseServerDropdown?: () => void;
  workspaces?: Workspace[];
  sessions?: SessionInfo[];
  onSelectWorkspace?: (workspaceId: string) => void;
  onCreateWorkspace?: (name: string, path: string) => Promise<void>;
  onDeleteWorkspace?: (workspaceId: string) => Promise<void>;
}

export const TopBar: React.FC<TopBarProps> = ({
  layoutMode,
  onChangeLayout,
  onOpenFileTransfer,
  onSessionConnected,
  onOpenBridgeSettings,
  activeWorkspaceId,
  isSettingsView = false,
  onBackToTerminal,
  slots,
  isServerDropdownOpen: controlledIsServerDropdownOpen,
  onToggleServerDropdown,
  onCloseServerDropdown,
  workspaces,
  sessions,
  onSelectWorkspace,
  onCreateWorkspace,
  onDeleteWorkspace,
}) => {
  const { t } = useI18n();
  const [localIsServerDropdownOpen, setLocalIsServerDropdownOpen] = useState(false);
  const isServerDropdownOpen = controlledIsServerDropdownOpen !== undefined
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

  const layoutIcons: { mode: LayoutMode; label: string; icon: React.ReactNode }[] = [
    { mode: 1, label: t.topbar.layout1, icon: <Layout1Icon /> },
    { mode: 2, label: t.topbar.layout2, icon: <Layout2Icon /> },
    { mode: 3, label: t.topbar.layout3, icon: <Layout3Icon /> },
    { mode: 4, label: t.topbar.layout4, icon: <Layout4Icon /> },
    { mode: 5, label: t.topbar.layout5, icon: <Layout5Icon /> },
    { mode: 6, label: t.topbar.layout6, icon: <Layout6Icon /> },
  ];

  return (
    <header className="h-10 px-3 flex items-center justify-between border-b border-veron-border bg-veron-sidebar text-veron-text select-none z-20 w-full shrink-0">
      <div className="flex items-center gap-2">
        {!isSettingsView && workspaces && onSelectWorkspace && (
          <WorkspaceSwitcher
            workspaces={workspaces}
            sessions={sessions || []}
            activeWorkspaceId={activeWorkspaceId || 'default'}
            onSelect={onSelectWorkspace}
            onCreate={onCreateWorkspace || (async () => {})}
            onDelete={onDeleteWorkspace || (async () => {})}
          />
        )}
        {isSettingsView ? (
          <button
            type="button"
            onClick={onBackToTerminal}
            title={`${t.topbar.backToTerminals} (Esc)`}
            className="flex items-center gap-1.5 px-2.5 py-1 rounded-xl bg-accent/20 border border-accent/40 text-accent text-xs font-semibold hover:bg-accent/30 transition-all press-scale"
          >
            <ArrowLeft className="w-3.5 h-3.5" />
            <span>{t.topbar.backToTerminals}</span>
            <kbd className="hidden sm:inline-block ml-1 px-1.5 py-0.5 rounded bg-accent/20 border border-accent/30 text-[10px] font-mono text-accent">
              Esc
            </kbd>
          </button>
        ) : (
          /* Segmented Layout Controls styled like AppRail */
          <div
            className="flex items-center gap-1"
            role="group"
            aria-label={t.topbar.layoutGroup}
          >
            {layoutIcons.map(({ mode, label, icon }) => {
              const isActive = layoutMode === mode;
              const hasSession = Boolean(slots && slots[mode - 1]);
              return (
                <button
                  key={mode}
                  type="button"
                  onClick={() => onChangeLayout(mode)}
                  title={hasSession ? `${label} • ${t.common.active}` : label}
                  aria-label={label}
                  aria-pressed={isActive}
                  className={`relative w-7 h-7 rounded-lg flex items-center justify-center transition-all press-scale ${
                    isActive
                      ? 'bg-accent/20 text-accent font-semibold border border-accent/40 shadow-sm'
                      : 'text-veron-muted hover:text-veron-text hover:bg-veron-control'
                  }`}
                >
                  {icon}
                  {hasSession && !isActive && (
                    <span className="absolute bottom-1 right-1 w-1 h-1 rounded-full bg-accent pointer-events-none" />
                  )}
                </button>
              );
            })}
          </div>
        )}
      </div>

      {/* Native frameless window drag region */}
      <WindowDragArea />

      {/* Right Action Tools - Matching AppRail style */}
      <div className="flex items-center gap-1.5">
        {/* File & Archive Transfer Button */}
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

        {/* SSH & Remote Servers Fast Launcher with Dropdown */}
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
