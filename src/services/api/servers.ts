import { RemoteServer, SessionInfo } from '../../types';
import { API_BASE, apiJson, apiVoid, getAuthToken } from './client';

/** Default SSH port used when a remote server does not specify one. */
export const DEFAULT_SSH_PORT = 22;

export async function fetchServers(): Promise<RemoteServer[]> {
  return apiJson('/api/servers', { errorMessage: 'Failed to fetch servers' });
}

export async function saveServer(server: Partial<RemoteServer>): Promise<RemoteServer> {
  return apiJson('/api/servers', {
    method: 'POST',
    body: server,
    errorMessage: 'Failed to save server',
  });
}

export async function deleteServer(id: string): Promise<void> {
  await apiVoid(`/api/servers/${encodeURIComponent(id)}`, {
    method: 'DELETE',
    errorMessage: 'Failed to delete server',
  });
}

export async function connectServer(
  id: string,
  params?: { workspace_id?: string; cmd?: string; name?: string; rows?: number; cols?: number }
): Promise<SessionInfo> {
  return apiJson(`/api/servers/${encodeURIComponent(id)}/connect`, {
    method: 'POST',
    body: params || {},
    errorMessage: 'Failed to connect to server',
  });
}

export async function setupServerKey(
  id: string,
  workspaceId?: string
): Promise<SessionInfo> {
  return apiJson(`/api/servers/${encodeURIComponent(id)}/setup-key`, {
    method: 'POST',
    body: { workspace_id: workspaceId },
    errorMessage: 'Failed to initialize SSH key setup session',
  });
}

export interface RemoteCapturesSyncResult {
  server_id: string;
  server_name: string;
  synced_count: number;
  total_bytes: number;
  skipped_count: number;
  filenames: string[];
}

export async function syncServerCaptures(serverId: string): Promise<RemoteCapturesSyncResult> {
  return apiJson(`/api/servers/${encodeURIComponent(serverId)}/sync-captures`, {
    method: 'POST',
    timeoutMs: 45000,
    errorMessage: 'Failed to sync captures from server',
  });
}

export interface RemoteCapturesClearResult {
  server_id: string;
  server_name: string;
  deleted_count: number;
  freed_bytes: number;
}

export async function clearServerCaptures(
  serverId: string,
  filename?: string
): Promise<RemoteCapturesClearResult> {
  const query = filename ? `?filename=${encodeURIComponent(filename)}` : '';
  return apiJson(`/api/servers/${encodeURIComponent(serverId)}/clear-captures${query}`, {
    method: 'POST',
    timeoutMs: 30000,
    errorMessage: 'Failed to clear captures on server',
  });
}

// ============================================================================
// Direct Server Filesystem Endpoints (/api/fs/...)
// Direct access to the Linux server VPS filesystem (e.g. ~ or /var/www)
// ============================================================================

export interface ServerFsListResponse {
  current_path: string;
  parent_path?: string | null;
  entries: {
    name: string;
    is_dir: boolean;
    size: number;
    modified_ms: number;
  }[];
}

export async function listServerFs(path?: string, serverId?: string): Promise<ServerFsListResponse> {
  const pathParam = path ? `&path=${encodeURIComponent(path)}` : '';
  const srvParam = serverId ? `&server_id=${encodeURIComponent(serverId)}` : '';
  return apiJson(`/api/fs/list?_t=${Date.now()}${pathParam}${srvParam}`, {
    errorMessage: 'Failed to list server directory',
  });
}

export async function uploadServerFs(
  path: string,
  file: File,
  autoExtract = true,
  serverId?: string
): Promise<{ success: boolean; filename: string; extracted: boolean; file_count: number; message: string }> {
  const formData = new FormData();
  formData.append('file', file);

  const extractParam = `&auto_extract=${autoExtract ? 'true' : 'false'}`;
  const pathParam = path ? `&path=${encodeURIComponent(path)}` : '';
  const srvParam = serverId ? `&server_id=${encodeURIComponent(serverId)}` : '';

  return apiJson(`/api/fs/upload?_t=${Date.now()}${extractParam}${pathParam}${srvParam}`, {
    method: 'POST',
    body: formData,
    timeoutMs: 60000,
    errorMessage: 'Failed to upload to server',
  });
}

export function getServerFsDownloadUrl(path: string, serverId?: string): string {
  const pathParam = `&path=${encodeURIComponent(path)}`;
  const srvParam = serverId ? `&server_id=${encodeURIComponent(serverId)}` : '';
  const token = getAuthToken();
  const tokenParam = token ? `&token=${encodeURIComponent(token)}` : '';
  return `${API_BASE}/api/fs/download?_t=${Date.now()}${pathParam}${srvParam}${tokenParam}`;
}

export async function createServerFsFolder(path: string, name: string, serverId?: string): Promise<void> {
  await apiVoid('/api/fs/mkdir', {
    method: 'POST',
    body: { path, name, server_id: serverId },
    errorMessage: 'Failed to create folder on server',
  });
}

export async function deleteServerFsItem(path: string, serverId?: string): Promise<void> {
  await apiVoid('/api/fs/delete', {
    method: 'DELETE',
    body: { path, server_id: serverId },
    errorMessage: 'Failed to delete item on server',
  });
}

// ============================================================================
// veron-bridge Status, Bootstrap, Restart & Logs Endpoints
// ============================================================================

export interface BridgeEnvSummary {
  has_bot_token: boolean;
  has_groq_key: boolean;
  allowed_user_ids: string;
  owner_chat_id: string;
  agy_timeout_seconds: number | null;
  bot_lang: string;
  telegram_topics_enabled: boolean;
}

export type BridgeBinarySource = 'bundled' | 'cached' | 'local' | 'github' | string;

export interface ServerBridgeStatus {
  server_id: string;
  installed: boolean;
  mind_installed: boolean;
  version: string | null;
  env_exists: boolean;
  env_summary: BridgeEnvSummary;
  service_active: string;
  service_enabled: boolean;
  local_binary_available: boolean;
  local_binary_size: number | null;
  binary_source: BridgeBinarySource;
  release_tag: string;
  github_download_available: boolean;
}

export interface InstallBridgePayload {
  telegram_bot_token?: string;
  allowed_user_ids?: string;
  owner_chat_id?: string;
  groq_api_key?: string;
  agy_timeout_seconds?: number;
  bot_lang?: 'en' | 'ru';
  telegram_topics_enabled?: boolean;
  start_service?: boolean;
  pin_configs?: boolean;
  force_download?: boolean;
  install_agent_instructions?: boolean;
}

export interface InstallBridgeResponse {
  success: boolean;
  version: string | null;
  mind_installed: boolean;
  binary_source: BridgeBinarySource;
  service_active: string;
  env_path: string;
  service_path: string;
  pinned_config_id: string | null;
  agent_instructions_path?: string | null;
  message: string;
}

export interface RestartBridgeResponse {
  success: boolean;
  service_active: string;
  message: string;
}

export interface BridgeLogsResponse {
  service_active: string;
  logs: string;
}

export async function fetchServerBridgeStatus(serverId: string): Promise<ServerBridgeStatus> {
  return apiJson(`/api/servers/${encodeURIComponent(serverId)}/bridge/status`, {
    timeoutMs: 25000,
    errorMessage: 'Failed to check veron-bridge status',
  });
}

export async function installServerBridge(
  serverId: string,
  payload: InstallBridgePayload = {}
): Promise<InstallBridgeResponse> {
  return apiJson(`/api/servers/${encodeURIComponent(serverId)}/bridge/install`, {
    method: 'POST',
    body: payload,
    timeoutMs: 120000,
    errorMessage: 'Failed to install veron-bridge on server',
  });
}

export async function restartServerBridge(serverId: string): Promise<RestartBridgeResponse> {
  return apiJson(`/api/servers/${encodeURIComponent(serverId)}/bridge/restart`, {
    method: 'POST',
    timeoutMs: 30000,
    errorMessage: 'Failed to restart veron-bridge service',
  });
}

export async function fetchServerBridgeLogs(serverId: string): Promise<BridgeLogsResponse> {
  return apiJson(`/api/servers/${encodeURIComponent(serverId)}/bridge/logs`, {
    timeoutMs: 25000,
    errorMessage: 'Failed to fetch veron-bridge logs',
  });
}
