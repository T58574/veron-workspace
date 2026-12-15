import { useMemo, useState, useCallback } from 'react';
import { AppView } from '../components/AppRail';
import { ServerTheme, ThemeSettings } from '../services/theme';
import { reconnectSession } from '../services/api';
import { SessionInfo } from '../types';
import { useI18n } from '../i18n';
import { useAppPreferences } from './useAppPreferences';
import { useServerSync } from './useServerSync';
import { useSessionRegistry } from './useSessionRegistry';
import { useWorkspaceRegistry } from './useWorkspaceRegistry';

interface UseWorkspaceSessionsProps {
  showToast: (msg: string) => void;
  activePaneIndex: number;
  setActivePaneIndex: React.Dispatch<React.SetStateAction<number>>;
  setMaximizedPaneIndex: React.Dispatch<React.SetStateAction<number | null>>;
  themeSettings: ThemeSettings;
  /** Hands the theme of the server to the theme module, which owns the merge. */
  syncThemeFromServer: (server: ServerTheme) => void;
  setActiveView: React.Dispatch<React.SetStateAction<AppView>>;
}

/**
 * The state of the workspaces and of the terminals.
 *
 * The state is split into four registries, each with one concern: the
 * workspaces and their layout, the sessions, the preferences of the app and
 * the synchronisation with the server. This hook composes them and derives
 * what the shell needs from them.
 */
export function useWorkspaceSessions({
  showToast,
  activePaneIndex,
  setActivePaneIndex,
  setMaximizedPaneIndex,
  themeSettings,
  syncThemeFromServer,
  setActiveView,
}: UseWorkspaceSessionsProps) {
  const { t } = useI18n();

  const workspace = useWorkspaceRegistry({
    showToast,
    setActiveView,
    setMaximizedPaneIndex,
    setActivePaneIndex,
  });

  const preferences = useAppPreferences({
    showToast,
    onWorkspacesRefreshed: (workspaces) => workspace.setWorkspaces(workspaces),
  });

  const sessionRegistry = useSessionRegistry({
    showToast,
    workspace,
    appSettings: preferences.appSettings,
    setMaximizedPaneIndex,
    setActivePaneIndex,
    setActiveView,
  });

  useServerSync({
    themeSettings,
    syncThemeFromServer,
    sessions: sessionRegistry,
    workspace,
    preferences: {
      setAppSettings: preferences.setAppSettings,
      setSystemInfo: preferences.setSystemInfo,
      setCapturesInfo: preferences.setCapturesInfo,
    },
  });

  const [reconnectSignals, setReconnectSignals] = useState<Record<string, number>>({});

  const handleReconnectSession = useCallback(async (sessionId: string) => {
    try {
      const restored = await reconnectSession(sessionId);
      sessionRegistry.setSessions((prev) =>
        prev.map((s) => (s.id === sessionId ? restored : s))
      );
      setReconnectSignals((prev) => ({
        ...prev,
        [sessionId]: (prev[sessionId] ?? 0) + 1,
      }));
    } catch {
      showToast(t.terminal.reconnectFailed);
    }
  }, [sessionRegistry, showToast, t.terminal.reconnectFailed]);

  const { sessions } = sessionRegistry;
  const { activeWsId, workspaceSlots, currentLayoutMode } = {
    ...workspace,
    ...sessionRegistry,
    currentLayoutMode: sessionRegistry.currentLayoutMode,
  };

  /**
   * Every session that keeps a mounted pane, with the grid slot it occupies.
   *
   * The pane belongs to the session, not to the slot: switching workspaces
   * only moves the panes around, so the terminals of the workspace you come
   * back to are still the ones you left, with their buffer intact.
   *
   * The empty slots of the active workspace are placeholders: they carry no
   * terminal, but they are where the user launches one.
   */
  const paneEntries = useMemo(() => {
    const visibleSlots = LAYOUT_SLOT_COUNT[currentLayoutMode] ?? 6;

    const entries: {
      id: string;
      session: SessionInfo | undefined;
      slot: number;
      isActiveWorkspace: boolean;
    }[] = sessions.map((session) => {
      const wsId = session.workspace_id || 'default';
      const slots = workspaceSlots[wsId] || [];
      const slot = slots.indexOf(session.id);
      const isActiveWorkspace = wsId === activeWsId;
      return {
        id: session.id,
        session,
        slot:
          isActiveWorkspace && slot >= 0 && slot < visibleSlots ? slot : -1,
        isActiveWorkspace,
      };
    });

    const activeSlots = workspaceSlots[activeWsId] || [];
    for (let i = 0; i < visibleSlots; i++) {
      if (!activeSlots[i]) {
        entries.push({
          id: `empty-${activeWsId}-${i}`,
          session: undefined,
          slot: i,
          isActiveWorkspace: true,
        });
      }
    }

    return entries;
  }, [sessions, workspaceSlots, activeWsId, currentLayoutMode]);

  const activeSession =
    sessionRegistry.getSessionForSlot(activePaneIndex) ||
    sessionRegistry.activeWorkspaceSessions[0] ||
    null;
  const activeSessionId = activeSession?.id || null;

  /** Adds a terminal to the workspace and opens a pane for it. */
  const splitPane = async () => {
    if (sessionRegistry.activeWorkspaceSessions.length >= 6) {
      showToast(t.toasts.workspaceLimitReached);
      return;
    }
    if (currentLayoutMode < 6) {
      workspace.setLayoutMode((currentLayoutMode + 1) as typeof currentLayoutMode);
    }
    await sessionRegistry.createTerminal();
  };

  return {
    // The workspaces and their layout
    workspaces: workspace.workspaces,
    setWorkspaces: workspace.setWorkspaces,
    activeWorkspaceId: workspace.activeWorkspaceId,
    activeWorkspace: workspace.activeWorkspace,
    activeWsId: workspace.activeWsId,
    isAntigravityWorkspace: workspace.isAntigravityWorkspace,
    workspaceSlots: workspace.workspaceSlots,
    setWorkspaceSlots: workspace.setWorkspaceSlots,
    workspaceLayouts: workspace.workspaceLayouts,
    setWorkspaceLayouts: workspace.setWorkspaceLayouts,
    workspaceRatios: workspace.workspaceRatios,
    currentSlots: workspace.currentSlots,
    currentLayoutMode,

    // The sessions
    sessions,
    activeWorkspaceSessions: sessionRegistry.activeWorkspaceSessions,
    activeSession,
    activeSessionId,
    paneEntries,
    getSessionForSlot: sessionRegistry.getSessionForSlot,

    // The information of the server
    systemInfo: preferences.systemInfo,
    capturesInfo: preferences.capturesInfo,
    setCapturesInfo: preferences.setCapturesInfo,
    appSettings: preferences.appSettings,
    reconnectSignals,
    capturePathFormat: preferences.capturePathFormat,

    // The actions
    handleSetLayoutMode: workspace.setLayoutMode,
    updateRatio: workspace.updateRatio,
    resetRatio: workspace.resetRatio,
    handleSelectWorkspace: workspace.selectWorkspace,
    handleCreateWorkspace: workspace.createWorkspaceAndSelect,
    handleDeleteWorkspace: workspace.deleteWorkspaceAndSelect,
    handleCreateSession: sessionRegistry.createTerminal,
    handleCloseSession: sessionRegistry.closeTerminal,
    handleSessionConnected: sessionRegistry.sessionConnected,
    handleRenameSession: sessionRegistry.renameTerminal,
    handleSplitPane: splitPane,
    handleSessionStatusChange: sessionRegistry.sessionStatusChanged,
    handleSessionActiveProcessChange: sessionRegistry.sessionActiveProcessChanged,
    handleSaveDefaultCwd: preferences.handleSaveDefaultCwd,
    handleSetCapturePathFormat: preferences.handleSetCapturePathFormat,
    handleUpdateSettings: preferences.handleUpdateSettings,
    handleReconnectSession,
  };
}

/** How many slots a layout mode puts on screen. */
const LAYOUT_SLOT_COUNT: Record<number, number> = {
  1: 1,
  2: 2,
  3: 3,
  4: 4,
  5: 5,
  6: 6,
};
