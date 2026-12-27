import { useCallback, useEffect, useState } from 'react';
import {
  AgyContextSnapshot,
  AgyUsageGroup,
  fetchAgyTelemetry,
} from '../services/api';

export interface AgyTelemetryState {
  context: AgyContextSnapshot | null;
  groups: AgyUsageGroup[];
  isRefreshing: boolean;
  lastQuotaFetchMs: number;
  lastContextFetchMs: number;
}

const CONTEXT_POLL_MS = 30_000;
const QUOTA_REFRESH_MS = 180_000;
const HOVER_STALE_MS = 60_000;
const MANUAL_COOLDOWN_MS = 5_000;

interface StoreEntry {
  serverId: string;
  cwd?: string;
  state: AgyTelemetryState;
  listeners: Set<() => void>;
  inFlight: boolean;
  timer: ReturnType<typeof setInterval> | null;
  initialTimer: ReturnType<typeof setTimeout> | null;
  visibilityListener: (() => void) | null;
}

const stores = new Map<string, StoreEntry>();

function defaultState(): AgyTelemetryState {
  return {
    context: null,
    groups: [],
    isRefreshing: false,
    lastQuotaFetchMs: 0,
    lastContextFetchMs: 0,
  };
}

function getOrCreateStore(key: string, serverId: string, cwd?: string): StoreEntry {
  let entry = stores.get(key);
  if (!entry) {
    entry = {
      serverId,
      cwd,
      state: defaultState(),
      listeners: new Set(),
      inFlight: false,
      timer: null,
      initialTimer: null,
      visibilityListener: null,
    };
    stores.set(key, entry);
  } else {
    entry.cwd = cwd;
  }
  return entry;
}

function emit(entry: StoreEntry) {
  entry.listeners.forEach((fn) => fn());
}

async function pollStore(
  key: string,
  options: { includeQuota?: boolean; force?: boolean } = {}
) {
  const entry = stores.get(key);
  if (!entry || entry.inFlight) return;
  if (!options.force && typeof document !== 'undefined' && document.visibilityState !== 'visible') {
    return;
  }

  const now = Date.now();
  const wantQuota =
    Boolean(options.includeQuota) ||
    entry.state.lastQuotaFetchMs === 0 ||
    now - entry.state.lastQuotaFetchMs >= QUOTA_REFRESH_MS;

  entry.inFlight = true;
  if (options.force) {
    entry.state = { ...entry.state, isRefreshing: true };
    emit(entry);
  }

  try {
    const res = await fetchAgyTelemetry({
      serverId: entry.serverId,
      cwd: entry.cwd,
      includeQuota: wantQuota,
      force: Boolean(options.force),
    });

    const ts = Date.now();
    entry.state = {
      context: res.context ?? entry.state.context,
      groups: Array.isArray(res.groups) && res.groups.length > 0 ? res.groups : entry.state.groups,
      isRefreshing: false,
      lastContextFetchMs: ts,
      lastQuotaFetchMs: wantQuota ? ts : entry.state.lastQuotaFetchMs,
    };
  } catch {
    entry.state = { ...entry.state, isRefreshing: false };
  } finally {
    entry.inFlight = false;
    emit(entry);
  }
}

function ensurePollingStarted(key: string, entry: StoreEntry) {
  if (entry.timer || entry.initialTimer) return;

  const isStale = Date.now() - entry.state.lastContextFetchMs >= CONTEXT_POLL_MS;
  if (isStale) {
    entry.initialTimer = setTimeout(() => {
      entry.initialTimer = null;
      void pollStore(key, { includeQuota: entry.state.lastQuotaFetchMs === 0 });
    }, 1500);
  }

  entry.timer = setInterval(() => {
    if (typeof document !== 'undefined' && document.visibilityState !== 'visible') return;
    void pollStore(key);
  }, CONTEXT_POLL_MS);

  if (typeof document !== 'undefined') {
    const onVis = () => {
      if (document.visibilityState === 'visible') {
        const age = Date.now() - entry.state.lastContextFetchMs;
        if (age >= CONTEXT_POLL_MS) {
          void pollStore(key);
        }
      }
    };
    entry.visibilityListener = onVis;
    document.addEventListener('visibilitychange', onVis);
  }
}

function stopPollingIfUnused(entry: StoreEntry) {
  if (entry.listeners.size > 0) return;
  if (entry.initialTimer) {
    clearTimeout(entry.initialTimer);
    entry.initialTimer = null;
  }
  if (entry.timer) {
    clearInterval(entry.timer);
    entry.timer = null;
  }
  if (entry.visibilityListener && typeof document !== 'undefined') {
    document.removeEventListener('visibilitychange', entry.visibilityListener);
    entry.visibilityListener = null;
  }
  // Keep cached state in `stores` so switching tabs or workspaces doesn't re-fetch immediately.
}

/**
 * Shared, deduplicated AGY context + 5h/weekly quota telemetry hook.
 * Multiple terminal panes connected to the same server share one polling loop
 * and one backend TTL cache.
 */
export function useAgyTelemetry(
  serverId: string | null | undefined,
  enabled: boolean,
  cwd?: string | null
) {
  const srvKey = serverId?.trim() || 'local';
  const normalizedCwd = cwd?.trim() || undefined;
  const key = normalizedCwd ? `${srvKey}::${normalizedCwd}` : srvKey;
  const [snapshot, setSnapshot] = useState<AgyTelemetryState>(() =>
    stores.get(key)?.state ?? defaultState()
  );

  useEffect(() => {
    if (!enabled) return;
    const entry = getOrCreateStore(key, srvKey, normalizedCwd);
    const sync = () => setSnapshot(entry.state);
    entry.listeners.add(sync);
    sync();
    ensurePollingStarted(key, entry);

    return () => {
      entry.listeners.delete(sync);
      stopPollingIfUnused(entry);
    };
  }, [key, srvKey, normalizedCwd, enabled]);

  const refreshIfStaleOnHover = useCallback(() => {
    if (!enabled) return;
    const entry = stores.get(key);
    if (!entry) return;
    if (Date.now() - entry.state.lastQuotaFetchMs >= HOVER_STALE_MS) {
      void pollStore(key, { includeQuota: true });
    }
  }, [key, enabled]);

  const forceRefresh = useCallback(() => {
    if (!enabled) return;
    const entry = stores.get(key);
    if (!entry) return;
    if (Date.now() - entry.state.lastContextFetchMs < MANUAL_COOLDOWN_MS) return;
    void pollStore(key, { includeQuota: true, force: true });
  }, [key, enabled]);

  return {
    ...snapshot,
    refreshIfStaleOnHover,
    forceRefresh,
  };
}
