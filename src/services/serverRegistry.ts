/**
 * The list of the servers, owned once.
 *
 * Six places fetched the list on their own: the browser, the file manager,
 * the task runner, the gallery, the server dropdown and the overlay of the
 * captures. Each of them kept its own copy of the state and its own
 * handling of the errors, and the browser was the only one that knew that
 * two entries may point at the same machine.
 *
 * The registry fetches the list, keeps it, and tells the readers when it
 * changes. The two views of the list live here as well: the servers as they
 * are configured, and the servers without the duplicates — one entry per
 * host and port, which is what a browser profile needs.
 */

import { RemoteServer } from '../types';
import {
  DEFAULT_SSH_PORT,
  deleteServer as deleteServerRequest,
  fetchServers,
  saveServer as saveServerRequest,
} from './api/servers';

let servers: RemoteServer[] = [];
let uniqueServers: RemoteServer[] = [];
let isLoaded = false;
let inFlight: Promise<RemoteServer[]> | null = null;

const listeners = new Set<() => void>();

function notify(): void {
  for (const listener of listeners) {
    listener();
  }
}

/** The servers without the duplicates: one entry per host and port. */
function dedupeServers(list: RemoteServer[]): RemoteServer[] {
  const unique: RemoteServer[] = [];
  const seen = new Set<string>();
  for (const server of list) {
    const key = `${server.host}:${server.port || DEFAULT_SSH_PORT}`;
    if (!seen.has(server.id) && !seen.has(key)) {
      seen.add(server.id);
      seen.add(key);
      unique.push(server);
    }
  }
  return unique;
}

/** The servers as they are configured. */
export function getServers(): RemoteServer[] {
  return servers;
}

/** The servers without the duplicates. */
export function getUniqueServers(): RemoteServer[] {
  return uniqueServers;
}

/** Calls back when the list of the servers changes. */
export function subscribeServers(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/**
 * The list of the servers.
 *
 * The list is fetched once and shared. A call that arrives while a fetch is
 * running waits for that fetch instead of starting a second one.
 */
export function loadServers(options: { force?: boolean } = {}): Promise<RemoteServer[]> {
  if (isLoaded && !options.force) return Promise.resolve(servers);
  if (inFlight) return inFlight;

  inFlight = fetchServers()
    .then((list) => {
      servers = list;
      uniqueServers = dedupeServers(list);
      isLoaded = true;
      notify();
      return servers;
    })
    .finally(() => {
      inFlight = null;
    });

  return inFlight;
}

/** The list is out of date: the next reader fetches it again. */
export function invalidateServers(): void {
  isLoaded = false;
}

/** Adds a server or changes one, and refreshes the list. */
export async function saveServer(server: Partial<RemoteServer>): Promise<RemoteServer> {
  const saved = await saveServerRequest(server);
  invalidateServers();
  await loadServers({ force: true });
  return saved;
}

/** Removes a server, and refreshes the list. */
export async function removeServer(id: string): Promise<void> {
  await deleteServerRequest(id);
  invalidateServers();
  await loadServers({ force: true });
}
