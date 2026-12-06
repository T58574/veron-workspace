import { useEffect, useRef, useState } from 'react';
import { LayoutMode, SessionInfo, Workspace } from '../types';
import { createWorkspace, deleteWorkspace, fetchWorkspaces, updateActiveState } from '../services/api';
import { PREFERENCE_KEYS, readJson, readString, writeJson, writeString } from '../services/preferences';
import { AppView } from '../components/AppRail';
import { useI18n } from '../i18n';

interface UseWorkspaceRegistryProps {
  showToast: (msg: string) => void;
  setActiveView: React.Dispatch<React.SetStateAction<AppView>>;
  setMaximizedPaneIndex: React.Dispatch<React.SetStateAction<number | null>>;
  setActivePaneIndex: React.Dispatch<React.SetStateAction<number>>;
}

/** The slots of a workspace that holds nothing yet. */
export const EMPTY_SLOTS: (string | null)[] = [null, null, null, null, null, null];

/**
 * The workspaces and the layout of each of them.
 *
 * A workspace owns the slots of its sessions, the layout mode of the grid and
 * the ratios of the dividers. The state is kept in the browser: the slots and
 * the ratios come back when the app starts.
 */
export function useWorkspaceRegistry({
  showToast,
  setActiveView,
  setMaximizedPaneIndex,
  setActivePaneIndex,
}: UseWorkspaceRegistryProps) {
  const { t, interpolate } = useI18n();

  const [workspaces, setWorkspaces] = useState<Workspace[]>([]);
  const workspacesRef = useRef<Workspace[]>([]);
  useEffect(() => {
    workspacesRef.current = workspaces;
  }, [workspaces]);

  const [activeWorkspaceId, setActiveWorkspaceId] = useState<string>(() => {
    return readString(PREFERENCE_KEYS.activeWorkspace, 'default');
  });
  const activeWorkspaceIdRef = useRef(activeWorkspaceId);
  useEffect(() => {
    activeWorkspaceIdRef.current = activeWorkspaceId;
  }, [activeWorkspaceId]);

  const [workspaceSlots, setWorkspaceSlots] = useState<Record<string, (string | null)[]>>(() => {
    return readJson<Record<string, (string | null)[]>>(PREFERENCE_KEYS.workspaceSlots, {});
  });

  useEffect(() => {
    writeJson(PREFERENCE_KEYS.workspaceSlots, workspaceSlots);
  }, [workspaceSlots]);

  const [workspaceLayouts, setWorkspaceLayouts] = useState<Record<string, LayoutMode>>({});

  const [workspaceRatios, setWorkspaceRatios] = useState<Record<string, Record<string, number>>>(() => {
    return readJson<Record<string, Record<string, number>>>(PREFERENCE_KEYS.layoutRatios, {});
  });
  // Mirror of `workspaceRatios` so the debounced save always persists the
  // latest values instead of the ones captured when the timer was scheduled.
  const workspaceRatiosRef = useRef<Record<string, Record<string, number>>>({});
  useEffect(() => {
    workspaceRatiosRef.current = workspaceRatios;
  }, [workspaceRatios]);

  const activeWorkspace =
    workspaces.find((w) => w.id === activeWorkspaceId) || workspaces[0];
  const activeWsId = activeWorkspace?.id || 'default';

  const isAntigravityWorkspace =
    activeWorkspace?.kind === 'antigravity' ||
    activeWorkspace?.name.toLowerCase().includes('antigravity') ||
    activeWorkspace?.name.toLowerCase().includes('agy');

  const currentSlots = workspaceSlots[activeWsId] || EMPTY_SLOTS;

  const setLayoutMode = (mode: LayoutMode) => {
    setWorkspaceLayouts((prev) => ({
      ...prev,
      [activeWsId]: mode,
    }));
  };

  const saveRatiosTimeoutRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  // Debounced persistence of the pane ratios. The timer is scheduled outside
  // the state updater (React may re-run updaters) and is cleared on unmount.
  useEffect(() => {
    return () => {
      if (saveRatiosTimeoutRef.current) {
        clearTimeout(saveRatiosTimeoutRef.current);
      }
    };
  }, []);

  const updateRatio = (key: string, value: number, min = 15, max = 85) => {
    const clamped = Math.max(min, Math.min(max, value));
    setWorkspaceRatios((prev) => ({
      ...prev,
      [activeWsId]: {
        ...prev[activeWsId],
        [key]: clamped,
      },
    }));

    if (saveRatiosTimeoutRef.current) {
      clearTimeout(saveRatiosTimeoutRef.current);
    }
    saveRatiosTimeoutRef.current = setTimeout(() => {
      writeJson(PREFERENCE_KEYS.layoutRatios, workspaceRatiosRef.current);
    }, 300);
  };

  const resetRatio = (key: string, defaultValue = 50) => {
    // The side effect lives next to the state change, not inside the updater:
    // React may re-run an updater.
    const current = workspaceRatiosRef.current;
    const next = {
      ...current,
      [activeWsId]: {
        ...current[activeWsId],
        [key]: defaultValue,
      },
    };
    setWorkspaceRatios(next);
    writeJson(PREFERENCE_KEYS.layoutRatios, next);
    showToast(t.toasts.layoutReset);
  };

  const selectWorkspace = (wsId: string) => {
    setActiveView('terminals');
    setActiveWorkspaceId(wsId);
    writeString(PREFERENCE_KEYS.activeWorkspace, wsId);
    setMaximizedPaneIndex(null);
    setActivePaneIndex(0);
    updateActiveState(wsId, undefined);
  };

  const createWorkspaceAndSelect = async (name: string, path?: string) => {
    try {
      const created = await createWorkspace(name, path);
      const ws = await fetchWorkspaces().catch(() => [] as Workspace[]);
      if (ws.length > 0) {
        setWorkspaces(ws);
      } else {
        setWorkspaces((prev) => [...prev, created]);
      }
      selectWorkspace(created.id);
      showToast(interpolate(t.workspace.created, { name: created.name }));
    } catch {
      showToast(t.workspace.createFailed);
    }
  };

  const deleteWorkspaceAndSelect = async (wsId: string) => {
    if (wsId === 'default') {
      return;
    }
    try {
      const ok = await deleteWorkspace(wsId);
      if (!ok) {
        showToast(t.workspace.deleteFailed);
        return;
      }
      const ws = await fetchWorkspaces().catch(() => [] as Workspace[]);
      setWorkspaces(ws);
      setWorkspaceSlots((prev) => {
        if (!prev[wsId]) return prev;
        const next = { ...prev };
        delete next[wsId];
        return next;
      });
      if (activeWorkspaceIdRef.current === wsId) {
        selectWorkspace(ws[0]?.id || 'default');
      }
      showToast(t.workspace.deleted);
    } catch {
      showToast(t.workspace.deleteFailed);
    }
  };

  /**
   * Brings the slots of every workspace in line with the sessions that exist.
   *
   * A slot keeps the session it holds as long as that session is alive, and
   * a session that has no slot yet takes the first free one.
   */
  const syncWorkspaceSlots = (
    currentWorkspaces: Workspace[],
    allSessions: SessionInfo[]
  ) => {
    setWorkspaceSlots((prev) => {
      let changed = false;
      const next: Record<string, (string | null)[]> = { ...prev };

      for (const ws of currentWorkspaces) {
        const wsSessions = allSessions.filter(
          (s) => s.workspace_id === ws.id || (!s.workspace_id && ws.id === 'default')
        );
        const prevSlots = prev[ws.id] || EMPTY_SLOTS;
        const existingSlots = [...prevSlots];

        const seen = new Set<string>();
        for (let i = 0; i < 6; i++) {
          const sid = existingSlots[i];
          if (sid) {
            if (seen.has(sid) || !wsSessions.some((s) => s.id === sid)) {
              existingSlots[i] = null;
            } else {
              seen.add(sid);
            }
          }
        }

        for (const sess of wsSessions) {
          if (!seen.has(sess.id)) {
            const emptyIdx = existingSlots.findIndex((s) => s === null);
            if (emptyIdx !== -1) {
              existingSlots[emptyIdx] = sess.id;
              seen.add(sess.id);
            }
          }
        }

        const isSame =
          prevSlots.length === existingSlots.length &&
          prevSlots.every((s, i) => s === existingSlots[i]);
        if (!isSame) {
          next[ws.id] = existingSlots;
          changed = true;
        }
      }

      return changed ? next : prev;
    });
  };

  return {
    workspaces,
    setWorkspaces,
    workspacesRef,
    activeWorkspaceId,
    activeWorkspaceIdRef,
    setActiveWorkspaceId,
    activeWorkspace,
    activeWsId,
    isAntigravityWorkspace,
    workspaceSlots,
    setWorkspaceSlots,
    workspaceLayouts,
    setWorkspaceLayouts,
    workspaceRatios,
    currentSlots,
    setLayoutMode,
    updateRatio,
    resetRatio,
    selectWorkspace,
    createWorkspaceAndSelect,
    deleteWorkspaceAndSelect,
    syncWorkspaceSlots,
  };
}

export type WorkspaceRegistry = ReturnType<typeof useWorkspaceRegistry>;
