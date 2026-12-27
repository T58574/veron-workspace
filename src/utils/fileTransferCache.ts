import type { ServerFileItem } from '../components/FileTransferRemotePanel';

export interface CachedDirListing {
  entries: ServerFileItem[];
  currentPath: string;
  parentPath: string | null;
  fetchedAt: number;
}

const DIR_FRESH_MS = 30_000;
const MAX_CACHE_ENTRIES = 80;

const dirCache = new Map<string, CachedDirListing>();
let lastServerId: string | null = null;
const lastPathByServer = new Map<string, string>();

function makeKey(serverId: string, path: string): string {
  const norm = path.replace(/\/+$/, '') || '/';
  return `${serverId}::${norm}`;
}

export function getCachedDirectory(
  serverId: string,
  path: string
): { listing: CachedDirListing; isFresh: boolean } | null {
  const hit = dirCache.get(makeKey(serverId, path));
  if (!hit) return null;
  return {
    listing: hit,
    isFresh: Date.now() - hit.fetchedAt < DIR_FRESH_MS,
  };
}

export function setCachedDirectory(
  serverId: string,
  requestedPath: string,
  listing: Omit<CachedDirListing, 'fetchedAt'>
): void {
  const entry: CachedDirListing = { ...listing, fetchedAt: Date.now() };
  if (dirCache.size >= MAX_CACHE_ENTRIES) {
    const oldestKey = dirCache.keys().next().value;
    if (oldestKey) dirCache.delete(oldestKey);
  }
  dirCache.set(makeKey(serverId, requestedPath), entry);
  dirCache.set(makeKey(serverId, listing.currentPath), entry);
  lastServerId = serverId;
  lastPathByServer.set(serverId, listing.currentPath);
}

export function invalidateCachedDirectory(serverId: string, path: string): void {
  dirCache.delete(makeKey(serverId, path));
}

export function getLastFileTransferState(): {
  serverId: string | null;
  getPathForServer: (srvId: string) => string | undefined;
} {
  return {
    serverId: lastServerId,
    getPathForServer: (srvId: string) => lastPathByServer.get(srvId),
  };
}
