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

export interface AgyUsageBucket {
  id: string;
  name: string;
  description?: string | null;
  window: '5h' | 'weekly' | string;
  remaining_fraction: number;
  reset_time?: string | null;
}

export interface AgyUsageGroup {
  name: string;
  description?: string | null;
  buckets: AgyUsageBucket[];
}

export interface AgyConversationSummary {
  conversation_id: string;
  title: string;
  workspace: string;
  model?: string | null;
  percent: number;
  remaining_percent: number;
  used_tokens: number;
  max_tokens: number;
  is_thinking: boolean;
  is_active: boolean;
  last_modified_ms: number;
}

export interface AgyContextSnapshot {
  used_tokens: number;
  remaining_tokens: number;
  max_tokens: number;
  percent: number;
  remaining_percent: number;
  input_tokens: number;
  cache_read_tokens: number;
  output_tokens: number;
  model?: string | null;
  is_thinking: boolean;
  conversation_id: string;
  title?: string | null;
  workspace?: string | null;
  last_modified_ms: number;
}

export interface AgyUsageResponse {
  ok: boolean;
  groups: AgyUsageGroup[];
  error?: string | null;
  server_id?: string | null;
  cached?: boolean;
}

export interface AgyTelemetryResponse {
  ok: boolean;
  server_id?: string | null;
  context?: AgyContextSnapshot | null;
  conversations?: AgyConversationSummary[];
  groups: AgyUsageGroup[];
  cached_context: boolean;
  cached_quota: boolean;
  error?: string | null;
}

export async function fetchAgyTelemetry(options: {
  serverId?: string | null;
  cwd?: string | null;
  conversationId?: string | null;
  title?: string | null;
  includeQuota?: boolean;
  force?: boolean;
} = {}): Promise<AgyTelemetryResponse> {
  const params = new URLSearchParams();
  if (options.serverId) params.set('server_id', options.serverId);
  if (options.cwd) params.set('cwd', options.cwd);
  if (options.conversationId) params.set('conversation_id', options.conversationId);
  if (options.title) params.set('title', options.title);
  if (options.includeQuota) params.set('include_quota', 'true');
  if (options.force) params.set('force', 'true');
  const qs = params.toString();
  return apiJson<AgyTelemetryResponse>(`/api/agy/telemetry${qs ? `?${qs}` : ''}`, {
    timeoutMs: 25000,
    errorMessage: 'Failed to fetch AGY telemetry',
  });
}

export async function fetchAgyUsage(
  serverId?: string | null,
  force = false
): Promise<AgyUsageResponse> {
  const params = new URLSearchParams();
  if (serverId) params.set('server_id', serverId);
  if (force) params.set('force', 'true');
  const qs = params.toString();
  return apiJson<AgyUsageResponse>(`/api/agy/usage${qs ? `?${qs}` : ''}`, {
    timeoutMs: 25000,
    errorMessage: 'Failed to fetch AGY quota usage',
  });
}
