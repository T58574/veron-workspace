import React, { useEffect, useState, useCallback, useRef } from 'react';
import { SessionInfo } from './types';
import { updateActiveState } from './services/api';
import { TopBar } from './components/TopBar';
import { UpdateBanner } from './components/UpdateBanner';
import { TerminalPane } from './components/TerminalPane';
import { BrowserSidePanel } from './components/BrowserSidePanel';
import { DragGhostOverlay } from './components/DragGhostOverlay';
import { AppOverlayViews } from './components/AppOverlayViews';
import { MobileView } from './components/MobileView';
import { AppRail, AppView } from './components/AppRail';
import type { SettingsTabId } from './components/settings/SettingsNav';
import { GridLayout } from './components/GridLayout';
import { useAppShortcuts } from './hooks/useAppShortcuts';
import { useThemeSettings } from './hooks/useThemeSettings';
import { useBrowserPanel } from './hooks/useBrowserPanel';
import { usePaneDragDrop } from './hooks/usePaneDragDrop';
import { useWorkspaceSessions } from './hooks/useWorkspaceSessions';

/** A pane of the grid: the session it shows and the slot it occupies. */
interface PaneEntry {
  id: string;
  session?: SessionInfo;
  slot: number;
  isActiveWorkspace: boolean;
}

export const App: React.FC = () => {
  const [activePaneIndex, setActivePaneIndex] = useState<number>(0);
  const [maximizedPaneIndex, setMaximizedPaneIndex] = useState<number | null>(null);
  const [isRemoteModalOpen, setIsRemoteModalOpen] = useState(false);
  const [activeView, setActiveView] = useState<AppView>('terminals');
  const [settingsInitialTab, setSettingsInitialTab] = useState<SettingsTabId | null>(null);
  const [settingsBridgeServerId, setSettingsBridgeServerId] = useState<string | null>(null);
  const [isFileTransferModalOpen, setIsFileTransferModalOpen] = useState(false);
  const [transferTargetWsId, setTransferTargetWsId] = useState<string>('');
  const [isServerDropdownOpen, setIsServerDropdownOpen] = useState(false);
  const [toast, setToast] = useState<string | null>(null);
  const [isMobile, setIsMobile] = useState<boolean>(window.innerWidth < 768);
  const toastTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  // Last (workspace, session) pair pushed to the backend. Focusing a pane
  // fires on every mouse press, and without this guard each press produced
  // an HTTP request even when nothing had actually changed.
  const lastActiveStateRef = useRef<string>('');

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    // A single timer for the whole toast: a second toast within three
    // seconds must not be dismissed early by the first one's timer.
    if (toastTimerRef.current) {
      clearTimeout(toastTimerRef.current);
    }
    toastTimerRef.current = setTimeout(() => {
      setToast(null);
      toastTimerRef.current = null;
    }, 3000);
  }, []);

  useEffect(() => {
    return () => {
      if (toastTimerRef.current) {
        clearTimeout(toastTimerRef.current);
      }
    };
  }, []);

  const {
    themeSettings,
    activeTheme,
    syncFromServer: syncThemeFromServer,
    handleSelectTheme,
    handleSaveCustomTheme,
    handleDeleteCustomTheme,
    handleSetFontSize,
    handleSetLineHeight,
    handleResetTypography,
  } = useThemeSettings(showToast);

  const {
    sessions,
    workspaces,
    systemInfo,
    capturesInfo,
    setCapturesInfo,
    activeWsId,
    isAntigravityWorkspace,
    activeWorkspaceSessions,
    setWorkspaceSlots,
    currentSlots,
    currentLayoutMode,
    handleSetLayoutMode,
    workspaceRatios,
    updateRatio,
    resetRatio,
    appSettings,
    handleSaveDefaultCwd,
    handleUpdateSettings,
    reconnectSignals,
    capturePathFormat,
    handleSetCapturePathFormat,
    handleSelectWorkspace,
    handleCreateWorkspace,
    handleDeleteWorkspace,
    handleCreateSession,
    handleCloseSession,
    handleRenameSession,
    handleSplitPane,
    handleSessionConnected,
    handleSessionStatusChange,
    handleSessionActiveProcessChange,
    handleReconnectSession,
    paneEntries,
    activeSessionId,
  } = useWorkspaceSessions({
    showToast,
    activePaneIndex,
    setActivePaneIndex,
    setMaximizedPaneIndex,
    themeSettings,
    syncThemeFromServer,
    setActiveView,
  });

  const {
    isBrowserOpen,
    browserWidth,
    browserUrl,
    browserServerId,
    isResizingBrowser,
    handleToggleBrowser,
    handleStartResizeBrowser,
    handleResizeBrowser,
    handleUpdateUrl,
    handleUpdateServerId,
  } = useBrowserPanel();

  const { draggingSlot, dragOverSlot, handleStartDrag } = usePaneDragDrop({
    activeWsId,
    setWorkspaceSlots,
    setActivePaneIndex,
    showToast,
  });

  useAppShortcuts({
    activeView,
    setActiveView,
    activePaneIndex,
    setActivePaneIndex,
    maximizedPaneIndex,
    setMaximizedPaneIndex,
    currentSlots,
    onSplitPane: handleSplitPane,
    onCloseSession: handleCloseSession,
    onToggleBrowser: () => handleToggleBrowser(),
    onToggleRemoteModal: () => setIsRemoteModalOpen((prev) => !prev),
    showToast,
  });

  useEffect(() => {
    const handleResize = () => {
      setIsMobile(window.innerWidth < 768);
    };
    window.addEventListener('resize', handleResize);
    return () => window.removeEventListener('resize', handleResize);
  }, []);

  const isBrowserOccluded =
    isServerDropdownOpen ||
    isRemoteModalOpen ||
    isFileTransferModalOpen ||
    activeView !== 'terminals';

  // Mobile View
  if (isMobile) {
    return (
      <MobileView
        workspaces={workspaces}
        activeWorkspaceId={activeWsId}
        onSelectWorkspace={(wsId) => handleSelectWorkspace(wsId)}
        sessions={activeWorkspaceSessions}
        allSessions={sessions}
        activeSessionId={activeSessionId}
        onSelectSession={(id, wsId) => {
          const targetWsId = wsId || activeWsId;
          if (targetWsId !== activeWsId) {
            handleSelectWorkspace(targetWsId);
          }
          setWorkspaceSlots((prev) => {
            const existing = prev[targetWsId]
              ? [...prev[targetWsId]]
              : [null, null, null, null, null, null];
            existing[0] = id;
            return { ...prev, [targetWsId]: existing };
          });
          updateActiveState(targetWsId, id);
        }}
        onCreateSession={(shell, wsId) => handleCreateSession(shell, wsId || activeWsId)}
        activeTheme={activeTheme}
        fontFamily={themeSettings.fontFamily}
        fontSize={themeSettings.fontSize}
        lineHeight={themeSettings.lineHeight}
      />
    );
  }

  const renderPane = (pane: PaneEntry) => {
    const s = pane.session;
    const idx = pane.slot;
    const isVisible = idx >= 0;
    const isFocused = isVisible && activePaneIndex === idx;
    return (
      <div
        // The key carries the session id: the pane belongs to the session,
        // not to the slot. Switching workspaces or changing the grid layout
        // therefore moves the pane instead of rebuilding it.
        key={pane.id}
        data-slot-index={isVisible ? idx : undefined}
        className="flex-1 flex w-full h-full min-w-0 min-h-0 p-1 relative"
      >
        <TerminalPane
          session={s}
          isActive={isFocused}
          isMaximized={isVisible && maximizedPaneIndex === idx}
          reconnectSignal={s ? reconnectSignals[s.id] : undefined}
          onReconnect={s ? () => handleReconnectSession(s.id) : undefined}
          onFocus={() => {
            if (!isVisible) return;
            setActivePaneIndex(idx);
            if (!s) return;
            const key = `${activeWsId}:${s.id}`;
            if (lastActiveStateRef.current !== key) {
              lastActiveStateRef.current = key;
              updateActiveState(activeWsId, s.id);
            }
          }}
          onClose={() => {
            if (s) handleCloseSession(s.id);
          }}
          onMaximize={() =>
            setMaximizedPaneIndex(maximizedPaneIndex === idx ? null : idx)
          }
          onSplit={handleSplitPane}
          onOpenBrowser={(url, serverId) => {
            handleToggleBrowser(url, serverId ?? s?.server_id ?? null);
          }}
          onRename={(name) => {
            if (s) handleRenameSession(s.id, name);
          }}
          onStatusChange={handleSessionStatusChange}
          onActiveProcessChange={handleSessionActiveProcessChange}
          activeTheme={activeTheme}
          onToast={showToast}
          capturePathFormat={capturePathFormat}
          isAntigravity={pane.isActiveWorkspace && isAntigravityWorkspace}
          slotIndex={isVisible ? idx : undefined}
          onStartDrag={handleStartDrag}
          isDragOver={isVisible && dragOverSlot === idx}
          fontFamily={themeSettings.fontFamily}
          fontSize={themeSettings.fontSize}
          lineHeight={themeSettings.lineHeight}
        />
      </div>
    );
  };

  return (
    <div className="flex w-screen h-screen bg-veron-bg text-veron-text overflow-hidden select-none font-sans">
      {/* 1. App Rail */}
      <AppRail
        activeView={activeView}
        onSelectView={setActiveView}
        isRemoteModalOpen={isRemoteModalOpen}
        onToggleRemoteModal={() => setIsRemoteModalOpen(!isRemoteModalOpen)}
        isBrowserOpen={isBrowserOpen}
        onToggleBrowser={() => {
          handleToggleBrowser();
          if (activeView !== 'terminals') {
            setActiveView('terminals');
          }
        }}
      />

      {/* 2. Main Workspace Layout (Terminals & Grid) - Preserved when in settings or other full-screen views */}
      <div
        className="flex-1 flex flex-col min-w-0 min-h-0 bg-veron-bg relative overflow-hidden"
        style={{ display: activeView === 'terminals' ? 'flex' : 'none' }}
      >
        <TopBar
          layoutMode={currentLayoutMode}
          onChangeLayout={handleSetLayoutMode}
          onOpenFileTransfer={() => {
            setTransferTargetWsId(activeWsId);
            setIsFileTransferModalOpen(true);
          }}
          isServerDropdownOpen={isServerDropdownOpen}
          onToggleServerDropdown={() => setIsServerDropdownOpen((prev) => !prev)}
          onCloseServerDropdown={() => setIsServerDropdownOpen(false)}
          onSessionConnected={handleSessionConnected}
          onOpenBridgeSettings={(serverId) => {
            setSettingsInitialTab('bridge');
            setSettingsBridgeServerId(serverId);
            setActiveView('settings');
          }}
          activeWorkspaceId={activeWsId}
          workspaces={workspaces}
          sessions={sessions}
          onSelectWorkspace={handleSelectWorkspace}
          onCreateWorkspace={handleCreateWorkspace}
          onDeleteWorkspace={handleDeleteWorkspace}
          isSettingsView={false}
          onBackToTerminal={() => setActiveView('terminals')}
          slots={currentSlots}
        />

        <UpdateBanner onToast={showToast} />

        {/* Workspace Layout Container (Terminals on the left, Resizable Browser side panel on the right) */}
        <main className="flex-1 p-2 min-h-0 min-w-0 overflow-hidden flex flex-row gap-2">
          {/* Active Workspace Terminal Grid */}
          <div className="flex-1 min-h-0 min-w-0 overflow-hidden flex flex-col">
            <GridLayout
              layoutMode={currentLayoutMode}
              maximizedPaneIndex={maximizedPaneIndex}
              renderPane={renderPane}
              panes={paneEntries}
              ratios={workspaceRatios[activeWsId] || {}}
              onUpdateRatio={updateRatio}
              onResetRatio={resetRatio}
            />
          </div>

          {/* Resizable Browser Side Panel */}
          <BrowserSidePanel
            isOpen={isBrowserOpen}
            width={browserWidth}
            url={browserUrl}
            serverId={browserServerId}
            isResizing={isResizingBrowser}
            isOccluded={isBrowserOccluded}
            onClose={() => handleToggleBrowser()}
            onStartResize={handleStartResizeBrowser}
            onResize={handleResizeBrowser}
            onUpdateUrl={handleUpdateUrl}
            onUpdateServerId={handleUpdateServerId}
            onToast={showToast}
            onOpenSettings={() => setActiveView('settings')}
            activeSessionId={activeSessionId}
          />
        </main>
      </div>

      <DragGhostOverlay
        draggingSlot={draggingSlot}
        dragOverSlot={dragOverSlot}
      />

      {/* Full-Screen Views & Modal Overlays */}
      <AppOverlayViews
        activeView={activeView}
        onBackToTerminal={() => {
          setSettingsInitialTab(null);
          setActiveView('terminals');
        }}
        onSelectView={(view) => {
          if (view !== 'settings') {
            setSettingsInitialTab(null);
          }
          setActiveView(view);
        }}
        activeTheme={activeTheme}
        themeSettings={themeSettings}
        onSelectTheme={handleSelectTheme}
        onSaveCustomTheme={handleSaveCustomTheme}
        onDeleteCustomTheme={handleDeleteCustomTheme}
        onSetFontSize={handleSetFontSize}
        onSetLineHeight={handleSetLineHeight}
        onResetTypography={handleResetTypography}
        capturesInfo={capturesInfo}
        setCapturesInfo={setCapturesInfo}
        capturePathFormat={capturePathFormat}
        onSetCapturePathFormat={handleSetCapturePathFormat}
        systemInfo={systemInfo}
        isRemoteModalOpen={isRemoteModalOpen}
        setIsRemoteModalOpen={setIsRemoteModalOpen}
        defaultCwd={appSettings.default_cwd || ''}
        onSaveDefaultCwd={handleSaveDefaultCwd}
        appSettings={appSettings}
        onUpdateSettings={handleUpdateSettings}
        onToast={showToast}
        isFileTransferModalOpen={isFileTransferModalOpen}
        setIsFileTransferModalOpen={setIsFileTransferModalOpen}
        workspaces={workspaces}
        transferTargetWsId={transferTargetWsId}
        activeWsId={activeWsId}
        settingsInitialTab={settingsInitialTab}
        settingsBridgeServerId={settingsBridgeServerId}
      />

      {toast && (
        <div
          role="status"
          aria-live="polite"
          className="fixed bottom-4 right-4 z-50 px-3.5 py-2 rounded-xl bg-veron-elevated text-veron-text border border-accent/40 shadow-card text-xs font-medium animate-slide-up select-none flex items-center gap-2"
        >
          <span className="w-1.5 h-1.5 rounded-full bg-accent animate-pulse" />
          <span>{toast}</span>
        </div>
      )}
    </div>
  );
};

export default App;
