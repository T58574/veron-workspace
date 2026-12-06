import { useEffect, useRef, useState } from 'react';
import { SessionInfo, VeronSettings } from '../types';
import {
  closeSession,
  createSession,
  fetchSessions,
  renameSession,
  updateActiveState,
} from '../services/api';
import { generateUniqueSessionName } from '../utils/sessionUtils';
import { useI18n } from '../i18n';
import { EMPTY_SLOTS, WorkspaceRegistry } from './useWorkspaceRegistry';

interface UseSessionRegistryProps {
  showToast: (msg: string) => void;
  workspace: WorkspaceRegistry;
  appSettings: VeronSettings;
  setMaximizedPaneIndex: React.Dispatch<React.SetStateAction<number | null>>;
  setActivePaneIndex: React.Dispatch<React.SetStateAction<number>>;
  setActiveView: React.Dispatch<React.SetStateAction<import('../components/AppRail').AppView>>;
}

/**
 * The sessions of the app and the actions that change them.
 *
 * The registry owns the list and the set of the sessions that the server has
 * not reported yet: the poll snapshot can be older than the create request,
 * and without them the new terminal blinks out and lands in another slot.
 */
export function useSessionRegistry({
  showToast,
  workspace,
  appSettings,
  setMaximizedPaneIndex,
  setActivePaneIndex,
  setActiveView,
}: UseSessionRegistryProps) {
  const { t, interpolate } = useI18n();

  const [sessions, setSessions] = useState<SessionInfo[]>([]);
  // Mirror of `sessions` for use inside long-lived callbacks (the poller),
  // which would otherwise close over a stale array.
  const sessionsRef = useRef<SessionInfo[]>([]);
  useEffect(() => {
    sessionsRef.current = sessions;
  }, [sessions]);

  // Sessions created locally that the server has not reported yet.
  const pendingSessionIdsRef = useRef<Set<string>>(new Set());

  const { activeWsId, activeWorkspace, currentSlots } = workspace;

  const activeWorkspaceSessions = sessions.filter(
    (s) => s.workspace_id === activeWsId || (!s.workspace_id && activeWsId === 'default')
  );

  /**
   * The layout mode of the active workspace.
   *
   * A workspace that was never set follows the number of its sessions: a
   * fresh workspace shows exactly as many panes as it has terminals.
   */
  const currentLayoutMode = (workspace.workspaceLayouts[activeWsId] ||
    Math.min(Math.max(activeWorkspaceSessions.length, 1), 6)) as import('../types').LayoutMode;

  const createTerminal = async (shell?: string, wsId?: string) => {
    const targetWsId = wsId || activeWsId;
    const targetWs = workspace.workspaces.find((w) => w.id === targetWsId) || activeWorkspace;
    const isAgy =
      targetWs?.kind === 'antigravity' ||
      targetWs?.name.toLowerCase().includes('antigravity') ||
      targetWs?.name.toLowerCase().includes('agy');
    const targetSessions = sessions.filter(
      (s) => s.workspace_id === targetWsId || (!s.workspace_id && targetWsId === 'default')
    );

    if (targetSessions.length >= 6) {
      showToast(t.toasts.workspaceLimitReached);
      return;
    }

    try {
      const nextIndex = targetSessions.length + 1;
      const sessionName = isAgy ? `Antigravity ${nextIndex}` : generateUniqueSessionName(sessions);
      const initCmd = isAgy ? 'agy\r' : undefined;

      const targetCwd =
        targetWsId === 'default' && appSettings.default_cwd
          ? appSettings.default_cwd
          : (targetWs?.path || appSettings.default_cwd || undefined);

      const newSession = await createSession({
        shell,
        workspace_id: targetWsId,
        cwd: targetCwd,
        name: sessionName,
        init_cmd: initCmd,
      });

      // Mark the session as pending so the poller keeps it until the server
      // reports it back.
      pendingSessionIdsRef.current.add(newSession.id);
      setSessions((prev) => [...prev, newSession]);

      workspace.setWorkspaceSlots((prev) => {
        const existing = prev[targetWsId] ? [...prev[targetWsId]] : [...EMPTY_SLOTS];
        const emptyIdx = existing.findIndex((s) => s === null);
        if (emptyIdx !== -1) {
          existing[emptyIdx] = newSession.id;
          if (targetWsId === activeWsId) {
            setActivePaneIndex(emptyIdx);
          }
        }
        return { ...prev, [targetWsId]: existing };
      });

      if (targetWsId === activeWsId) {
        const newCount = targetSessions.length + 1;
        const targetMode = Math.min(
          Math.max(currentLayoutMode, newCount),
          6
        ) as import('../types').LayoutMode;
        workspace.setWorkspaceLayouts((prev) => ({ ...prev, [targetWsId]: targetMode }));
      }

      updateActiveState(targetWsId, newSession.id);
      showToast(interpolate(t.toasts.sessionCreated, { name: newSession.name }));
    } catch {
      showToast(t.toasts.sessionCreateFailed);
    }
  };

  const closeTerminal = async (id: string) => {
    try {
      await closeSession(id);

      const targetSession = sessions.find((s) => s.id === id);
      const targetWsId = targetSession?.workspace_id || activeWsId;

      setSessions((prev) => prev.filter((s) => s.id !== id));

      workspace.setWorkspaceSlots((prev) => {
        const next = { ...prev };
        for (const wsId in next) {
          const remaining = next[wsId].filter((sid) => sid && sid !== id);
          const compacted: (string | null)[] = [...EMPTY_SLOTS];
          for (const [idx, sid] of remaining.entries()) {
            if (idx < 6) compacted[idx] = sid;
          }
          next[wsId] = compacted;
        }
        return next;
      });

      const remainingCount = sessions.filter(
        (s) =>
          (s.workspace_id === targetWsId || (!s.workspace_id && targetWsId === 'default')) &&
          s.id !== id
      ).length;

      const adaptedMode = Math.max(1, Math.min(6, remainingCount)) as import('../types').LayoutMode;
      workspace.setWorkspaceLayouts((prev) => ({
        ...prev,
        [targetWsId]: adaptedMode,
      }));

      setActivePaneIndex((prev) => Math.max(0, Math.min(prev, Math.max(0, remainingCount - 1))));
      setMaximizedPaneIndex(null);

      showToast(t.toasts.sessionClosed);
    } catch {
      showToast(t.toasts.sessionCloseFailed);
    }
  };

  /** Puts a session that came from a remote server into a free slot. */
  const sessionConnected = async (sessionId: string) => {
    try {
      const list = await fetchSessions();
      setSessions(list);
      setMaximizedPaneIndex(null);
      setActiveView('terminals');

      const currentSlotsList = workspace.workspaceSlots[activeWsId]
        ? [...workspace.workspaceSlots[activeWsId]]
        : [...EMPTY_SLOTS];

      let targetSlot = currentSlotsList.indexOf(sessionId);
      if (targetSlot === -1) {
        targetSlot = currentSlotsList.findIndex((s) => s === null);
        if (targetSlot !== -1) {
          currentSlotsList[targetSlot] = sessionId;
        }
      }

      const wsSessionsCount = list.filter(
        (s) => s.workspace_id === activeWsId || (!s.workspace_id && activeWsId === 'default')
      ).length;

      const neededMode = Math.min(
        Math.max(
          currentLayoutMode,
          targetSlot !== -1 ? targetSlot + 1 : 2,
          wsSessionsCount > 1 ? 2 : 1
        ),
        6
      ) as import('../types').LayoutMode;

      workspace.setWorkspaceSlots((prev) => {
        const existing = prev[activeWsId] ? [...prev[activeWsId]] : [...EMPTY_SLOTS];
        let slotIdx = existing.indexOf(sessionId);
        if (slotIdx === -1) {
          slotIdx = existing.findIndex((s) => s === null);
          if (slotIdx !== -1) {
            existing[slotIdx] = sessionId;
          }
        }
        return { ...prev, [activeWsId]: existing };
      });

      if (targetSlot !== -1) {
        setActivePaneIndex(targetSlot);
      }

      workspace.setWorkspaceLayouts((prev) => ({
        ...prev,
        [activeWsId]: neededMode,
      }));

      showToast(t.toasts.remoteConnected);
    } catch (e) {
      console.error(e);
      showToast(t.toasts.remoteConnectFailed);
    }
  };

  const renameTerminal = async (id: string, newName: string) => {
    try {
      await renameSession(id, newName);
      setSessions((prev) =>
        prev.map((s) => (s.id === id ? { ...s, name: newName } : s))
      );
      showToast(interpolate(t.toasts.sessionRenamed, { name: newName }));
    } catch {
      showToast(t.toasts.sessionRenameFailed);
    }
  };

  const getSessionForSlot = (idx: number): SessionInfo | undefined => {
    const sid = currentSlots[idx];
    if (!sid) return undefined;
    return sessions.find((s) => s.id === sid);
  };

  const sessionStatusChanged = (
    sessionId: string,
    status: 'idle' | 'busy' | 'completed' | 'failed'
  ) => {
    setSessions((prev) => {
      const existing = prev.find((s) => s.id === sessionId);
      if (existing && existing.status === status) return prev;
      return prev.map((s) => (s.id === sessionId ? { ...s, status } : s));
    });
  };

  const sessionActiveProcessChanged = (sessionId: string, activeProcess: string | null) => {
    setSessions((prev) =>
      prev.map((s) => (s.id === sessionId ? { ...s, active_process: activeProcess ?? undefined } : s))
    );
  };

  return {
    sessions,
    setSessions,
    sessionsRef,
    pendingSessionIdsRef,
    activeWorkspaceSessions,
    currentLayoutMode,
    createTerminal,
    closeTerminal,
    sessionConnected,
    renameTerminal,
    getSessionForSlot,
    sessionStatusChanged,
    sessionActiveProcessChanged,
  };
}

export type SessionRegistry = ReturnType<typeof useSessionRegistry>;
