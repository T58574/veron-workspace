import { useCallback, useEffect, useState } from 'react';
import {
  AgyContextSnapshot,
  AgyConversationSummary,
  AgyUsageGroup,
  fetchAgyTelemetry,
  fetchAgyUsage,
} from '../services/api';

export interface AgyTelemetryState {
  context: AgyContextSnapshot | null;
  conversations: AgyConversationSummary[];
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
  conversationId?: string;
  title?: string;
  fallbackQuotaServerId?: string;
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
    conversations: [],
    groups: [],
    isRefreshing: false,
    lastQuotaFetchMs: 0,
    lastContextFetchMs: 0,
  };
}

function getOrCreateStore(
  key: string,
  serverId: string,
  cwd?: string,
  conversationId?: string,
  title?: string,
  fallbackQuotaServerId?: string
): StoreEntry {
  let entry = stores.get(key);
  if (!entry) {
    entry = {
      serverId,
      cwd,
      conversationId,
      title,
      fallbackQuotaServerId,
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
    entry.conversationId = conversationId;
    entry.title = title;
    entry.fallbackQuotaServerId = fallbackQuotaServerId;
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
      conversationId: entry.conversationId,
      title: entry.title,
      includeQuota: wantQuota,
      force: Boolean(options.force),
    });

    let nextGroups =
      Array.isArray(res.groups) && res.groups.length > 0 ? res.groups : entry.state.groups;

    // If local session has no quota groups, fall back to the first configured remote server.
    if (
      wantQuota &&
      nextGroups.length === 0 &&
      entry.serverId === 'local' &&
      entry.fallbackQuotaServerId &&
      entry.fallbackQuotaServerId !== 'local'
    ) {
      try {
        const remoteUsage = await fetchAgyUsage(entry.fallbackQuotaServerId, Boolean(options.force));
        if (Array.isArray(remoteUsage.groups) && remoteUsage.groups.length > 0) {
          nextGroups = remoteUsage.groups;
        }
      } catch {
        // Keep previous groups if fallback fails.
      }
    }

    const ts = Date.now();
    entry.state = {
      context: res.context ?? entry.state.context,
      conversations:
        Array.isArray(res.conversations) && res.conversations.length > 0
          ? res.conversations
          : entry.state.conversations,
      groups: nextGroups,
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
    }, 800);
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
}

export interface UseAgyTelemetryOptions {
  conversationId?: string | null;
  title?: string | null;
  fallbackQuotaServerId?: string | null;
}

/**
 * Shared, deduplicated AGY context + 5h/7d quota telemetry hook.
 */
export function useAgyTelemetry(
  serverId: string | null | undefined,
  enabled: boolean,
  cwd?: string | null,
  options?: UseAgyTelemetryOptions
) {
  const srvKey = serverId?.trim() || 'local';
  const normalizedCwd = cwd?.trim() || undefined;
  const convId = options?.conversationId?.trim() || undefined;
  const titleHint = options?.title?.trim() || undefined;
  const fallbackQuotaServerId = options?.fallbackQuotaServerId?.trim() || undefined;
  const key = `${srvKey}::${convId || normalizedCwd || '*'}::${titleHint || ''}`;
  const [snapshot, setSnapshot] = useState<AgyTelemetryState>(() =>
    stores.get(key)?.state ?? defaultState()
  );

  useEffect(() => {
    if (!enabled) return;
    const entry = getOrCreateStore(
      key,
      srvKey,
      normalizedCwd,
      convId,
      titleHint,
      fallbackQuotaServerId
    );
    const sync = () => setSnapshot(entry.state);
    entry.listeners.add(sync);
    sync();
    ensurePollingStarted(key, entry);

    return () => {
      entry.listeners.delete(sync);
      stopPollingIfUnused(entry);
    };
  }, [key, srvKey, normalizedCwd, convId, titleHint, fallbackQuotaServerId, enabled]);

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
