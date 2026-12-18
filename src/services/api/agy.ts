import { apiJson } from './client';
import { AgyThemeFile } from '../agyTheme';

export interface AgyThemeTargetResult {
  ok: boolean;
  skipped: boolean;
  reason?: string;
  error?: string;
}

export interface AgyThemeServerResult extends AgyThemeTargetResult {
  server_id: string;
  server_name: string;
}

export interface AgyThemeSyncResponse {
  local: AgyThemeTargetResult | null;
  servers: AgyThemeServerResult[];
  synced_count: number;
}

export interface AgyHubStatusResponse {
  running: boolean;
  server_id?: string | null;
  local_port?: number;
  remote_port?: number;
  pid?: number;
  url?: string;
  reused: boolean;
}

export async function syncAgyTheme(
  themeJson: AgyThemeFile,
  options: {
    setActiveScheme?: boolean;
    syncLocal?: boolean;
    syncServers?: boolean;
    serverIds?: string[];
  } = {}
): Promise<AgyThemeSyncResponse> {
  return apiJson<AgyThemeSyncResponse>('/api/agy/theme/sync', {
    method: 'POST',
    body: {
      theme_json: themeJson,
      set_active_scheme: options.setActiveScheme ?? false,
      sync_local: options.syncLocal ?? true,
      sync_servers: options.syncServers ?? true,
      server_ids: options.serverIds,
    },
    timeoutMs: 25000,
    errorMessage: 'Failed to sync theme to AGY CLI',
  });
}

export async function getAgyHubStatus(serverId?: string | null): Promise<AgyHubStatusResponse> {
  const qs = serverId ? `?server_id=${encodeURIComponent(serverId)}` : '';
  return apiJson<AgyHubStatusResponse>(`/api/agy/hub/status${qs}`, {
    timeoutMs: 5000,
    errorMessage: 'Failed to query AGY Hub status',
  });
}

export async function startAgyHub(serverId?: string | null): Promise<AgyHubStatusResponse> {
  return apiJson<AgyHubStatusResponse>('/api/agy/hub/start', {
    method: 'POST',
    body: { server_id: serverId ?? null },
    timeoutMs: 30000,
    errorMessage: 'Failed to start AGY Hub',
  });
}

export async function stopAgyHub(
  serverId?: string | null
): Promise<{ success: boolean; stopped: boolean }> {
  return apiJson<{ success: boolean; stopped: boolean }>('/api/agy/hub/stop', {
    method: 'POST',
    body: { server_id: serverId ?? null },
    timeoutMs: 15000,
    errorMessage: 'Failed to stop AGY Hub',
  });
}
