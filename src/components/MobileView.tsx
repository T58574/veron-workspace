import React, { useState } from 'react';
import { ChevronDown } from 'lucide-react';
import { SessionInfo, Workspace } from '../types';
import { AntigravityIcon } from './AntigravityIcon';
import { VeronLogo } from './VeronLogo';
import { VeronTheme } from '../services/theme';
import { useI18n } from '../i18n';
import { MobileToolbar } from './MobileToolbar';
import { MobileSessionPicker } from './MobileSessionPicker';
import { useMobileTerminal } from '../hooks/useMobileTerminal';

interface MobileViewProps {
  workspaces: Workspace[];
  activeWorkspaceId: string;
  onSelectWorkspace: (id: string) => void;
  sessions: SessionInfo[];
  allSessions: SessionInfo[];
  activeSessionId: string | null;
  onSelectSession: (id: string, wsId?: string) => void;
  onCreateSession: (shell?: string, wsId?: string) => void;
  activeTheme: VeronTheme;
  fontFamily?: string;
  fontSize?: number;
  lineHeight?: number;
}

export const MobileView: React.FC<MobileViewProps> = ({
  workspaces,
  activeWorkspaceId,
  onSelectWorkspace,
  sessions,
  allSessions,
  activeSessionId,
  onSelectSession,
  onCreateSession,
  activeTheme,
  fontFamily,
  fontSize,
  lineHeight,
}) => {
  const { t } = useI18n();
  const [isSessionPickerOpen, setIsSessionPickerOpen] = useState(false);

  const activeWorkspace =
    workspaces.find((w) => w.id === activeWorkspaceId) || workspaces[0];
  const isAgyWorkspace =
    activeWorkspace?.kind === 'antigravity' ||
    activeWorkspace?.name.toLowerCase().includes('antigravity') ||
    activeWorkspace?.name.toLowerCase().includes('agy');

  const activeSession =
    sessions.find((s) => s.id === activeSessionId) ||
    sessions[0] ||
    allSessions.find((s) => s.id === activeSessionId) ||
    allSessions[0];

  const {
    containerRef,
    viewportHeight,
    isScrolledUp,
    sendKey,
    scrollToBottom,
  } = useMobileTerminal({
    activeSession,
    activeTheme,
    fontFamily,
    fontSize,
    lineHeight,
  });

  const isCurrentSessionAgy =
    isAgyWorkspace ||
    activeSession?.name.toLowerCase().includes('antigravity') ||
    activeSession?.name.toLowerCase().includes('agy');

  return (
    <div
      style={{ height: `${viewportHeight}px` }}
      className="flex flex-col w-full bg-veron-bg text-veron-text overflow-hidden select-none"
    >
      {/* Top Mobile Bar */}
      <div className="h-11 px-3 flex items-center justify-between border-b border-veron-border bg-veron-sidebar shrink-0 z-30">
        <div className="flex items-center gap-2">
          <VeronLogo className="w-5 h-5 shrink-0" />
          <span className="font-semibold text-xs tracking-wider uppercase font-mono text-veron-text">
            Veron
          </span>
          {activeWorkspace && (
            // `xs` is not a Tailwind breakpoint, so the badge was invisible on every
            // screen size. Show it from 420px up instead.
            <span className="hidden min-[420px]:inline text-[11px] px-2 py-0.5 rounded bg-veron-control border border-veron-border text-veron-muted max-w-[100px] truncate">
              {activeWorkspace.name}
            </span>
          )}
        </div>

        {/* Session Switcher Pill */}
        <div className="relative">
          <button
            onClick={() => setIsSessionPickerOpen(!isSessionPickerOpen)}
            className="flex items-center gap-1.5 px-3 py-1 rounded-full bg-accent/10 border border-accent/25 text-xs font-medium text-accent max-w-[190px]"
          >
            {isCurrentSessionAgy ? (
              <AntigravityIcon size={13} mode="gradient" className="shrink-0" />
            ) : (
              <span className="w-1.5 h-1.5 rounded-full bg-accent shrink-0" />
            )}
            <span className="truncate">{activeSession?.name || t.mobile.sessionTitle}</span>
            <ChevronDown className="w-3.5 h-3.5 opacity-70 shrink-0" />
          </button>

          <MobileSessionPicker
            isOpen={isSessionPickerOpen}
            onClose={() => setIsSessionPickerOpen(false)}
            workspaces={workspaces}
            activeWorkspaceId={activeWorkspaceId}
            onSelectWorkspace={onSelectWorkspace}
            sessions={sessions}
            allSessions={allSessions}
            activeSessionId={activeSession?.id ?? null}
            onSelectSession={onSelectSession}
            onCreateSession={onCreateSession}
            activeWorkspace={activeWorkspace}
            isAgyWorkspace={isAgyWorkspace}
          />
        </div>
      </div>

      {/* Terminal Viewport */}
      <div
        className="flex-1 relative w-full overflow-hidden p-1.5"
        style={{ touchAction: 'none', backgroundColor: 'var(--veron-terminal-bg)' }}
      >
        <div ref={containerRef} className="w-full h-full" style={{ touchAction: 'none', backgroundColor: 'var(--veron-terminal-bg)' }} />
        {isScrolledUp && (
          <button
            type="button"
            onClick={scrollToBottom}
            className="absolute bottom-3 right-3 z-20 flex items-center gap-1.5 px-3 py-1.5 rounded-full bg-veron-card/95 border border-accent/40 text-accent text-xs font-medium shadow-pop backdrop-blur-md active:scale-95 transition-all"
          >
            <ChevronDown className="w-3.5 h-3.5" />
            <span>{t.mobile.bottom}</span>
          </button>
        )}
      </div>

      {/* Mobile Developer Toolbar & Command Input */}
      <MobileToolbar
        onSendKey={sendKey}
        onSendInput={sendKey}
      />
    </div>
  );
};
