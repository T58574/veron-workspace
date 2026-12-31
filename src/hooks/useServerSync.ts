import { useEffect, useRef } from 'react';
import { SessionInfo } from '../types';
import {
  fetchCapturesInfo,
  fetchSessions,
  fetchSettings,
  fetchSystemInfo,
  fetchWorkspaces,
  updateSettings,
} from '../services/api';
import { ServerTheme, ThemeSettings } from '../services/theme';
import { PREFERENCE_KEYS, readString, saveDefaultCwd, writeString } from '../services/preferences';
import { useLatest } from './useLatest';
import { SessionRegistry } from './useSessionRegistry';
import { WorkspaceRegistry } from './useWorkspaceRegistry';

interface UseServerSyncProps {
  themeSettings: ThemeSettings;
  /** Hands the theme of the server to the theme module, which owns the merge. */
  syncThemeFromServer: (server: ServerTheme) => void;
  sessions: SessionRegistry;
  workspace: WorkspaceRegistry;
  preferences: {
    setAppSettings: React.Dispatch<React.SetStateAction<import('../types').VeronSettings>>;
    setSystemInfo: React.Dispatch<React.SetStateAction<import('../types').SystemInfo | null>>;
    setCapturesInfo: React.Dispatch<React.SetStateAction<import('../types').CapturesInfo | null>>;
  };
}

/**
 * Keeps the app in line with the server.
 *
 * The initial load reads everything at once. After that a poll runs every
 * three seconds: the sessions and the workspaces on every tick, the settings
 * and the captures every fifth one, because they change rarely.
 */
export function useServerSync({
  themeSettings,
  syncThemeFromServer,
  sessions: sessionRegistry,
  workspace,
  preferences,
}: UseServerSyncProps) {
  // The initial load runs exactly once, but it reads the current theme and
  // the current workspace. Reading them through refs keeps the effect from
  // re-running (and re-loading everything) when they change.
  const themeSettingsRef = useLatest(themeSettings);
  const activeWorkspaceIdRef = useLatest(workspace.activeWorkspaceId);

  // The registries are rebuilt on every render. The poll must not restart
  // because of that, so it reads them through stable refs.
  const sessionsLatest = useLatest(sessionRegistry);
  const workspaceLatest = useLatest(workspace);
  const preferencesLatest = useLatest(preferences);
  const lastServerActiveWsRef = useRef<string | undefined>(undefined);
  const lastServerActiveSessionRef = useRef<string | undefined>(undefined);

  useEffect(() => {
    const syncMobileActiveSession = (
      wsList: import('../types').Workspace[] | null,
      sessList: SessionInfo[] | null,
      sysActiveWsId?: string,
      sysActiveSessionId?: string
    ) => {
      if (window.innerWidth >= 768) return;
      const workspaces = wsList || workspaceLatest.current.workspacesRef.current;
      const sessions = sessList || sessionsLatest.current.sessionsRef.current;
      let targetWsId = workspaceLatest.current.activeWorkspaceIdRef.current;

      if (
        sysActiveWsId &&
        sysActiveWsId !== lastServerActiveWsRef.current &&
        workspaces.some((w) => w.id === sysActiveWsId)
      ) {
        lastServerActiveWsRef.current = sysActiveWsId;
        targetWsId = sysActiveWsId;
        workspaceLatest.current.setActiveWorkspaceId(sysActiveWsId);
        writeString(PREFERENCE_KEYS.activeWorkspace, sysActiveWsId);
      }

      if (
        sysActiveSessionId &&
        sysActiveSessionId !== lastServerActiveSessionRef.current &&
        sessions.some((s) => s.id === sysActiveSessionId)
      ) {
        lastServerActiveSessionRef.current = sysActiveSessionId;
        const matchedSession = sessions.find((s) => s.id === sysActiveSessionId);
        const sessionWsId = matchedSession?.workspace_id || targetWsId || 'default';
        if (workspaces.some((w) => w.id === sessionWsId)) {
          workspaceLatest.current.setActiveWorkspaceId(sessionWsId);
          writeString(PREFERENCE_KEYS.activeWorkspace, sessionWsId);
        }
        workspaceLatest.current.setWorkspaceSlots((prev) => {
          const existing = prev[sessionWsId]
            ? [...prev[sessionWsId]]
            : [null, null, null, null, null, null];
          if (existing[0] === sysActiveSessionId) return prev;
          const oldIdx = existing.indexOf(sysActiveSessionId);
          if (oldIdx > 0) {
            existing[oldIdx] = existing[0];
          }
          existing[0] = sysActiveSessionId;
          return { ...prev, [sessionWsId]: existing };
        });
      }
    };
    const loadData = async () => {
      try {
        const sys = await fetchSystemInfo().catch(() => null);
        if (sys) preferencesLatest.current.setSystemInfo(sys);

        const [sess, ws, caps, setts] = await Promise.all([
          fetchSessions().catch(() => []),
          fetchWorkspaces().catch(() => []),
          fetchCapturesInfo().catch(() => null),
          fetchSettings().catch(() => null),
        ]);

        if (setts) {
          preferencesLatest.current.setAppSettings(setts);
          if (setts.default_cwd) {
            saveDefaultCwd(setts.default_cwd);
          }
          if (setts.theme_id) {
            // The theme module owns the merge: the server knows the theme id
            // and the accent, the typography and the custom surfaces stay
            // local.
            syncThemeFromServer(setts);
          } else {
            // The server has no theme yet: the local one wins.
            updateSettings({
              theme_id: themeSettingsRef.current.selectedThemeId,
              custom_accent: themeSettingsRef.current.customAccent || '',
            }).catch(() => {});
          }
        }

        if (ws && ws.length > 0) {
          workspaceLatest.current.setWorkspaces(ws);
          const savedWsId = readString(PREFERENCE_KEYS.activeWorkspace);
          if ((window.innerWidth < 768 || !savedWsId || savedWsId === 'default') && sys?.active_workspace_id) {
            if (ws.some((w) => w.id === sys.active_workspace_id)) {
              workspaceLatest.current.setActiveWorkspaceId(sys.active_workspace_id);
              writeString(PREFERENCE_KEYS.activeWorkspace, sys.active_workspace_id);
            }
          } else if (!ws.some((w) => w.id === activeWorkspaceIdRef.current)) {
            workspaceLatest.current.setActiveWorkspaceId(ws[0].id);
          }
        }
        if (caps) preferencesLatest.current.setCapturesInfo(caps);
        if (sess) {
          sessionsLatest.current.setSessions(sess);
          if (ws) {
            workspaceLatest.current.syncWorkspaceSlots(ws, sess);
          }
          syncMobileActiveSession(ws, sess, sys?.active_workspace_id, sys?.active_session_id);
        }
      } catch (e) {
        console.error('Initial load error:', e);
      }
    };

    loadData();

    let pollCounter = 0;
    let inFlight = false;
    let cancelled = false;
    const interval = setInterval(async () => {
      if (inFlight || cancelled) return;
      inFlight = true;
      try {
        pollCounter++;
        const shouldPollMeta = pollCounter % 5 === 0;

        const isMobile = window.innerWidth < 768;
        const [sess, ws, caps, setts, sys] = await Promise.all([
          fetchSessions().catch(() => null),
          fetchWorkspaces().catch(() => null),
          shouldPollMeta ? fetchCapturesInfo().catch(() => null) : Promise.resolve(null),
          shouldPollMeta ? fetchSettings().catch(() => null) : Promise.resolve(null),
          isMobile ? fetchSystemInfo().catch(() => null) : Promise.resolve(null),
        ]);
        if (cancelled) return;

        if (setts) {
          preferencesLatest.current.setAppSettings((prev) => {
            const hasChanged =
              prev.default_cwd !== setts.default_cwd ||
              prev.theme_id !== setts.theme_id ||
              prev.custom_accent !== setts.custom_accent;
            return hasChanged ? setts : prev;
          });

          if (setts.theme_id) {
            syncThemeFromServer(setts);
          }
        }

        if (ws && ws.length > 0) {
          workspaceLatest.current.setWorkspaces((prev) => {
            const isSame =
              prev.length === ws.length &&
              prev.every((w, i) => w.id === ws[i].id && w.name === ws[i].name && w.path === ws[i].path);
            return isSame ? prev : ws;
          });
        }

        if (sess) {
          // The snapshot may have been taken before a locally created session
          // reached the server. Keep those sessions instead of dropping them,
          // otherwise the new terminal blinks out and lands in another slot.
          const serverIds = new Set(sess.map((s) => s.id));
          const registry = sessionsLatest.current;
          const notYetReported = registry.sessionsRef.current.filter(
            (s) => !serverIds.has(s.id) && registry.pendingSessionIdsRef.current.has(s.id)
          );
          for (const s of sess) {
            registry.pendingSessionIdsRef.current.delete(s.id);
          }
          const merged = notYetReported.length ? [...sess, ...notYetReported] : sess;

          registry.setSessions((prev) => mergeSessionStatus(prev, merged));
          workspaceLatest.current.syncWorkspaceSlots(
            ws || workspaceLatest.current.workspacesRef.current,
            merged
          );
          if (sys) {
            syncMobileActiveSession(ws, merged, sys.active_workspace_id, sys.active_session_id);
          }
        }

        if (caps) {
          preferencesLatest.current.setCapturesInfo((prev) => {
            if (prev && prev.count === caps.count && prev.size_bytes === caps.size_bytes) return prev;
            return caps;
          });
        }
      } catch {
        // Transient poll error; retry on next tick.
      } finally {
        inFlight = false;
      }
    }, 3000);

    return () => {
      cancelled = true;
      clearInterval(interval);
    };
  }, [
    themeSettingsRef,
    activeWorkspaceIdRef,
    syncThemeFromServer,
    sessionsLatest,
    workspaceLatest,
    preferencesLatest,
  ]);
}

/**
 * Merges the snapshot of the server into the state of the app.
 *
 * The status of a session is not taken from the server alone: a session that
 * was detected as busy or completed keeps that state until the server says
 * otherwise, because the agent detection of the terminal is more precise
 * than the status of the process.
 */
function mergeSessionStatus(
  prev: SessionInfo[],
  merged: SessionInfo[]
): SessionInfo[] {
  const isSame =
    prev.length === merged.length &&
    prev.every(
      (s, i) =>
        s.id === merged[i].id &&
        s.name === merged[i].name &&
        s.is_alive === merged[i].is_alive &&
        s.cwd === merged[i].cwd &&
        s.status === merged[i].status &&
        s.active_process === merged[i].active_process &&
        s.exit_code === merged[i].exit_code &&
        s.restored_command === merged[i].restored_command &&
        s.workspace_id === merged[i].workspace_id &&
        s.server_id === merged[i].server_id &&
        s.shell === merged[i].shell
    );
  if (isSame) return prev;

  return merged.map((newS) => {
    const existing = prev.find((p) => p.id === newS.id);
    let status: 'idle' | 'busy' | 'completed' | 'failed' = 'idle';
    if (!newS.is_alive) {
      status = 'failed';
    } else if (newS.status === 'busy') {
      status = 'busy';
    } else if (existing?.status === 'completed' || existing?.status === 'failed') {
      status = existing.status;
    } else if (existing?.status === 'busy') {
      if (existing.active_process && !newS.active_process && !newS.server_id) {
        status = 'completed';
      } else {
        status = 'busy';
      }
    } else {
      status = (newS.status as 'idle' | 'busy' | 'completed' | 'failed') || 'idle';
    }

    return {
      ...newS,
      status,
      active_process: newS.active_process || undefined,
    };
  });
}
