import { useSyncExternalStore } from 'react';
import { RemoteServer } from '../types';
import { getServers, getUniqueServers, subscribeServers } from '../services/serverRegistry';

/**
 * The servers, as they are configured.
 *
 * The list is owned by the registry: a change in the configuration reaches
 * every reader at once.
 */
export function useServers(): RemoteServer[] {
  return useSyncExternalStore(subscribeServers, getServers, getServers);
}

/**
 * The servers without the duplicates.
 *
 * Two entries may point at the same host and port — the same machine with a
 * different account. The browser needs one entry per machine, because every
 * machine has one profile.
 */
export function useUniqueServers(): RemoteServer[] {
  return useSyncExternalStore(subscribeServers, getUniqueServers, getUniqueServers);
}
