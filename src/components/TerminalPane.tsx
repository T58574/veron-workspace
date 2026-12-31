import React, { useCallback, useEffect, useRef, useState } from 'react';
import { ArrowDown } from 'lucide-react';
import { CapturePathFormat, SessionInfo } from '../types';
import { dismissRestoredCommand, exportSessionLog, sendSessionInput } from '../services/api';
import { VeronTheme } from '../services/theme';
import { TerminalSearchBar } from './TerminalSearchBar';
import { useI18n } from '../i18n';
import { IndicatorStatus } from './VeronStatusIndicator';
import { TerminalEmptySlot } from './terminal/TerminalEmptySlot';
import { TerminalHeader } from './terminal/TerminalHeader';
import { TerminalQuotaBar } from './terminal/TerminalQuotaBar';
import { useTerminalSearch } from './terminal/useTerminalSearch';
import { useTerminalClipboard } from './terminal/useTerminalClipboard';
import { useSmoothCursor } from './terminal/useSmoothCursor';
import { useTerminalStatus } from './terminal/useTerminalStatus';
import { useTerminalSession } from './terminal/useTerminalSession';

export interface TerminalPaneProps {
  session: SessionInfo | undefined;
  isActive: boolean;
  isMaximized: boolean;
  onFocus: () => void;
  onClose: () => void;
  onMaximize: () => void;
  onSplit: () => void;
  onRename?: (newName: string) => void;
  onStatusChange?: (sessionId: string, status: IndicatorStatus) => void;
  onActiveProcessChange?: (sessionId: string, activeProcess: string | null) => void;
  activeTheme: VeronTheme;
  onToast: (msg: string) => void;
  capturePathFormat?: CapturePathFormat;
  isAntigravity?: boolean;
  slotIndex?: number;
  onStartDrag?: (slotIdx: number, session: SessionInfo, e: React.PointerEvent) => void;
  isDragOver?: boolean;
  fontFamily?: string;
  fontSize?: number;
  lineHeight?: number;
  reconnectSignal?: number;
  onReconnect?: () => void;
}

export const TerminalPane: React.FC<TerminalPaneProps> = ({
  session,
  isActive,
  isMaximized,
  onFocus,
  onClose,
  onMaximize,
  onSplit,
  onRename,
  onStatusChange,
  onActiveProcessChange,
  onReconnect,
  activeTheme,
  onToast,
  capturePathFormat = 'absolute',
  isAntigravity = false,
  slotIndex,
  onStartDrag,
  isDragOver = false,
  fontFamily,
  fontSize,
  lineHeight,
  reconnectSignal,
}) => {
  const { t, interpolate } = useI18n();
  const containerRef = useRef<HTMLDivElement>(null);
  const paneRef = useRef<HTMLDivElement>(null);

  const [currentCwd, setCurrentCwd] = useState<string>('');
  const [pinnedForSession, setPinnedForSession] = useState<{
    sessionId: string;
    convId: string;
  } | null>(null);
  const [isEditingName, setIsEditingNameState] = useState(false);
  const [nameDraft, setNameDraft] = useState<string | null>(null);
  const [isExporting, setIsExporting] = useState(false);
  const [loadedSessionId, setLoadedSessionId] = useState<string | null>(null);

  const sessionId = session?.id;
  const sessionCwd = session?.cwd;
  const sessionName = session?.name;
  const pinnedConversationId =
    pinnedForSession && sessionId && pinnedForSession.sessionId === sessionId
      ? pinnedForSession.convId
      : null;
  const effectiveCwd = currentCwd || sessionCwd || '';
  const newName = isEditingName ? (nameDraft ?? sessionName ?? '') : (sessionName ?? '');
  const isLoading = Boolean(sessionId && loadedSessionId !== sessionId);

  const setIsEditingName = useCallback((editing: boolean) => {
    setIsEditingNameState(editing);
    if (!editing) {
      setNameDraft(null);
    }
  }, []);

  useEffect(() => {
    if (!sessionId) return;
    const timer = setTimeout(() => {
      setLoadedSessionId(sessionId);
    }, 400);
    return () => clearTimeout(timer);
  }, [sessionId]);

  // Status & process detection hook
  const {
    isBelling,
    setIsBelling,
    isAwaitingInput,
    sessionStatus,
    activeProcessTitle,
    activeProcessTitleRef,
    setActiveProcessTitle,
    isStatusFading,
    handleDismissStatus,
    checkAwaitingInputOrCompletion,
  } = useTerminalStatus({
    session,
    isAntigravity,
    onStatusChange,
    onActiveProcessChange,
  });

  // Search hook
  const termRefForSearch = useRef<any>(null);
  const {
    searchAddonRef,
    isSearchOpen,
    searchQuery,
    setSearchQuery,
    searchCaseSensitive,
    setSearchCaseSensitive,
    searchRegex,
    setSearchRegex,
    searchMatchIndex,
    setSearchMatchIndex,
    searchMatchTotal,
    setSearchMatchTotal,
    handleSearchNext,
    handleSearchPrev,
    handleCloseSearch,
    openSearch,
  } = useTerminalSearch({
    termRef: termRefForSearch,
    activeTheme,
  });

  // Terminal lifecycle & WebSocket session hook
  const performPasteRef = useRef<() => Promise<void>>(() => Promise.resolve());
  const cursorColOffsetRef = useRef<number>(0);
  const triggerCursorUpdateRef = useRef<((forceSnap?: boolean) => void) | null>(null);
  const {
    termRef,
    transportRef,
    isScrolledUp,
    linesScrolledUp,
    handleScrollToBottom,
  } = useTerminalSession({
    session,
    activeTheme,
    fontSize,
    fontFamily,
    lineHeight,
    containerRef,
    onToast,
    performPasteRef,
    openSearch,
    searchAddonRef,
    setSearchMatchIndex,
    setSearchMatchTotal,
    checkAwaitingInputOrCompletion,
    setCurrentCwd,
    setIsBelling,
    activeProcessTitleRef,
    setActiveProcessTitle,
    onActiveProcessChange,
    reconnectSignal,
    cursorColOffsetRef,
    triggerCursorUpdateRef,
  });

  // The search hook and the terminal both need the live terminal instance.
  // Writing the refs in an effect (instead of during render) keeps them
  // current without touching refs while React is rendering.
  useEffect(() => {
    termRefForSearch.current = termRef.current;
  });

  // Clipboard, drop, and image capture hook
  const { performPaste } = useTerminalClipboard({
    session,
    isActive,
    containerRef,
    paneRef,
    termRef,
    transportRef,
    capturePathFormat,
    onToast,
  });

  useEffect(() => {
    performPasteRef.current = performPaste;
  }, [performPaste, performPasteRef]);

  // Smooth gliding cursor hook
  useSmoothCursor({
    termRef,
    containerRef,
    isActive,
    cursorColOffsetRef,
    triggerCursorUpdateRef,
  });

  // Focus terminal when pane becomes active
  useEffect(() => {
    if (isActive && termRef.current) {
      termRef.current.focus();
    }
  }, [isActive, termRef]);

  const [restoredDismissed, setRestoredDismissed] = useState(false);
  const currentSessionId = session?.id;

  const handleRunRestoredCommand = useCallback(
    async (cmd: string) => {
      if (!currentSessionId) return;
      setRestoredDismissed(true);
      try {
        await sendSessionInput(currentSessionId, `${cmd}\r`);
        await dismissRestoredCommand(currentSessionId);
      } catch {
        onToast('Failed to send restored command');
      }
    },
    [currentSessionId, onToast]
  );

  const handleDismissRestoredCommand = useCallback(async () => {
    setRestoredDismissed(true);
    if (currentSessionId) {
      await dismissRestoredCommand(currentSessionId);
    }
  }, [currentSessionId]);

  const handleExportSession = async (e: React.MouseEvent) => {
    e.stopPropagation();
    if (!session?.id) return;
    setIsExporting(true);
    try {
      await exportSessionLog(session.id, session.name, 'text');
      onToast(`Exported ${session.name} log`);
    } catch (err) {
      console.error('Failed to export log', err);
      onToast('Failed to export session log');
    } finally {
      setIsExporting(false);
    }
  };

  if (!session) {
    return (
      <TerminalEmptySlot
        isAntigravity={isAntigravity}
        isDragOver={isDragOver}
        onSplit={onSplit}
      />
    );
  }

  const displayedProcess = activeProcessTitle || session?.active_process || null;

  return (
    <div
      ref={paneRef}
      onMouseDown={() => {
        // `onFocus` is called from the mouse down handler only: calling it
        // again on click produced a second "active state" request for every
        // single click in the terminal.
        onFocus();
        handleDismissStatus();
      }}
      onClick={() => {
        termRef.current?.focus();
      }}
      style={{ backgroundColor: 'var(--veron-terminal-bg)' }}
      className={`relative flex flex-col flex-1 min-w-0 min-h-0 rounded-xl overflow-hidden transition-all duration-200 ease-apple ${
        isDragOver
          ? 'border border-accent ring-1 ring-accent/50 bg-accent/5 shadow-pane-accent scale-[0.995]'
          : isBelling
          ? 'border border-accent shadow-pane-accent animate-pulse'
          : isActive
            ? 'border border-veron-borderStrong shadow-pane'
            : 'border border-veron-border hover:border-veron-borderStrong shadow-pane'
      }`}
    >
      {/* Subtle top-edge focus accent line */}
      {isActive && !isDragOver && !isBelling && (
        <div
          aria-hidden="true"
          className="pointer-events-none absolute top-0 inset-x-10 h-px bg-gradient-to-r from-transparent via-accent/65 to-transparent z-40"
        />
      )}
      {/* Precision Pane Header */}
      <TerminalHeader
        isActive={isActive}
        slotIndex={slotIndex}
        session={session}
        onStartDrag={onStartDrag}
        sessionStatus={sessionStatus}
        isStatusFading={isStatusFading}
        onDismissStatus={handleDismissStatus}
        isEditingName={isEditingName}
        setIsEditingName={setIsEditingName}
        newName={newName}
        setNewName={setNameDraft}
        onRename={onRename}
        displayedProcess={displayedProcess}
        currentCwd={effectiveCwd}
        isAntigravity={isAntigravity}
        isAwaitingInput={isAwaitingInput}
        onReconnect={onReconnect}
        restoredCommand={restoredDismissed ? null : session.restored_command}
        onRunRestoredCommand={handleRunRestoredCommand}
        onDismissRestoredCommand={handleDismissRestoredCommand}
        isExporting={isExporting}
        onExportSession={handleExportSession}
        onSplit={onSplit}
        isMaximized={isMaximized}
        onMaximize={onMaximize}
        onClose={onClose}
        centerSlot={
          <TerminalQuotaBar
            serverId={session.server_id ?? null}
            cwd={effectiveCwd || null}
            title={session.name}
            conversationId={pinnedConversationId}
            onSelectConversation={(convId) =>
              setPinnedForSession(convId && sessionId ? { sessionId, convId } : null)
            }
            enabled={Boolean(session.server_id && session.is_alive)}
            isActive={isActive}
          />
        }
      />

      {/* Terminal Viewport */}
      <div
        className="flex-1 relative w-full h-full overflow-hidden p-1.5"
        style={{ backgroundColor: 'var(--veron-terminal-bg)' }}
      >
        <div ref={containerRef} className="w-full h-full" style={{ backgroundColor: 'var(--veron-terminal-bg)' }} />

        {/* Floating In-Buffer Search Bar (Ctrl+F) */}
        <TerminalSearchBar
          isOpen={isSearchOpen}
          searchQuery={searchQuery}
          onSearchQueryChange={(val) => {
            setSearchQuery(val);
            handleSearchNext(val, searchCaseSensitive, searchRegex);
          }}
          searchMatchIndex={searchMatchIndex}
          searchMatchTotal={searchMatchTotal}
          searchCaseSensitive={searchCaseSensitive}
          onToggleCaseSensitive={() => {
            const next = !searchCaseSensitive;
            setSearchCaseSensitive(next);
            handleSearchNext(searchQuery, next, searchRegex);
          }}
          searchRegex={searchRegex}
          onToggleRegex={() => {
            const next = !searchRegex;
            setSearchRegex(next);
            handleSearchNext(searchQuery, searchCaseSensitive, next);
          }}
          onSearchNext={() => handleSearchNext()}
          onSearchPrev={() => handleSearchPrev()}
          onClose={handleCloseSearch}
        />

        {/* Pulsing Energy Sphere Loader on Launch */}
        {isLoading && (
          <div className="absolute inset-0 bg-veron-bg/95 backdrop-blur-sm flex flex-col items-center justify-center z-30 transition-opacity duration-300 pointer-events-none">
            <div className="relative flex items-center justify-center">
              <div className="absolute w-14 h-14 rounded-full bg-accent/20 animate-ping" />
              <div className="absolute w-10 h-10 rounded-full border border-accent/40 animate-pulse" />
              <div
                className="w-5 h-5 rounded-full shadow-accent animate-pulse"
                style={{
                  backgroundColor: activeTheme?.accent || 'var(--veron-accent)',
                  boxShadow: `0 0 20px var(--veron-accent), 0 0 8px var(--veron-accent-hover)`,
                }}
              />
            </div>
            <div className="mt-4 flex items-center gap-1.5 font-mono text-[10px] tracking-wider text-accent font-medium">
              <span className="w-1.5 h-1.5 rounded-full bg-accent animate-ping" />
              <span>{t.terminal.initializing}</span>
            </div>
          </div>
        )}

        {/* Floating "Scroll to Bottom" Quick Action Pill */}
        {isScrolledUp && (
          <button
            type="button"
            onClick={handleScrollToBottom}
            title={t.terminal.scrollToBottom}
            className="absolute bottom-4 right-5 z-30 flex items-center gap-1.5 px-3 py-1.5 rounded-full bg-accent hover:bg-accent-hover text-accent-fg font-semibold text-xs shadow-accent border border-accent/40 transition-all duration-200 ease-apple press-scale cursor-pointer animate-slide-up select-none"
          >
            <ArrowDown className="w-3.5 h-3.5 stroke-[2.5]" />
            <span>
              {linesScrolledUp > 1
                ? interpolate(t.terminal.bottomLines, { count: linesScrolledUp })
                : t.terminal.scrollToBottom}
            </span>
          </button>
        )}
      </div>
    </div>
  );
};
