import { useCallback, useEffect, useState } from 'react';
import { UpdateStateSnapshot } from '../types';
import {
  applyUpdate,
  checkForUpdates,
  downloadUpdate,
  fetchUpdaterStatus,
} from '../services/api';

const FAST_POLL_MS = 450;
const IDLE_POLL_MS = 60_000;

interface UpdaterStore {
  snapshot: UpdateStateSnapshot | null;
  busy: boolean;
  listeners: Set<() => void>;
  timer: ReturnType<typeof setTimeout> | null;
  inFlight: boolean;
}

const store: UpdaterStore = {
  snapshot: null,
  busy: false,
  listeners: new Set(),
  timer: null,
  inFlight: false,
};

function emit() {
  store.listeners.forEach((fn) => fn());
}

function isActiveStatus(status: UpdateStateSnapshot['status'] | undefined): boolean {
  return (
    status === 'checking' ||
    status === 'downloading' ||
    status === 'verifying' ||
    status === 'installing'
  );
}

function scheduleNextPoll() {
  if (store.timer) {
    clearTimeout(store.timer);
    store.timer = null;
  }
  if (store.listeners.size === 0) return;
  const delay = isActiveStatus(store.snapshot?.status) ? FAST_POLL_MS : IDLE_POLL_MS;
  store.timer = setTimeout(() => {
    store.timer = null;
    void refreshInternal();
  }, delay);
}

async function refreshInternal(): Promise<UpdateStateSnapshot | null> {
  if (store.inFlight) return store.snapshot;
  store.inFlight = true;
  try {
    const next = await fetchUpdaterStatus();
    store.snapshot = next;
    emit();
    return next;
  } catch {
    // Ignore transient errors while server restarts during update apply.
    return store.snapshot;
  } finally {
    store.inFlight = false;
    scheduleNextPoll();
  }
}

function setBusy(val: boolean) {
  if (store.busy === val) return;
  store.busy = val;
  emit();
}

function setSnapshot(next: UpdateStateSnapshot) {
  store.snapshot = next;
  emit();
  scheduleNextPoll();
}

/**
 * Shared reactive updater store so `GeneralSection` and `UpdateBanner` stay
 * synchronized immediately without duplicate polling timers.
 */
export function useUpdater() {
  const [, setTick] = useState(0);

  useEffect(() => {
    const sync = () => setTick((t) => t + 1);
    store.listeners.add(sync);

    if (!store.snapshot && !store.inFlight) {
      void refreshInternal();
    } else if (!store.timer) {
      scheduleNextPoll();
    }

    return () => {
      store.listeners.delete(sync);
      if (store.listeners.size === 0 && store.timer) {
        clearTimeout(store.timer);
        store.timer = null;
      }
    };
  }, []);

  const refresh = useCallback(async () => {
    return refreshInternal();
  }, []);

  const check = useCallback(async (): Promise<UpdateStateSnapshot> => {
    setBusy(true);
    try {
      const next = await checkForUpdates();
      setSnapshot(next);
      return next;
    } finally {
      setBusy(false);
    }
  }, []);

  const download = useCallback(async (): Promise<UpdateStateSnapshot> => {
    setBusy(true);
    try {
      const next = await downloadUpdate();
      setSnapshot(next);
      return next;
    } finally {
      setBusy(false);
    }
  }, []);

  const apply = useCallback(async (): Promise<void> => {
    setBusy(true);
    try {
      await applyUpdate();
      if (store.snapshot) {
        setSnapshot({ ...store.snapshot, status: 'installing' });
      }
    } catch (err) {
      setBusy(false);
      throw err;
    }
  }, []);

  const clearError = useCallback(() => {
    if (store.snapshot && store.snapshot.status === 'error') {
      setSnapshot({ ...store.snapshot, status: 'idle', error: null });
    }
  }, []);

  return {
    snapshot: store.snapshot,
    busy: store.busy,
    refresh,
    check,
    download,
    apply,
    clearError,
  };
}
