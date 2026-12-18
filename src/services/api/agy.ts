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
