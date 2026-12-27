import { apiJson } from './client';

export type ControlMode = 'off' | 'observe' | 'full';

export interface DetectedBrowser {
  kind: string;
  name: string;
  path: string;
}

export interface BrowserDiscovery {
  detected: DetectedBrowser[];
  firefox_found: boolean;
  selected: DetectedBrowser | null;
}

export interface BrowserRuntimeStatus {
  running: boolean;
  pid: number | null;
  cdp_port: number | null;
  executable: string | null;
  profile_dir: string;
  browser_version: string | null;
  discovery: BrowserDiscovery;
}

export interface CaptureMeta {
  monitor_id: string;
  origin_x: number;
  origin_y: number;
  source_width: number;
  source_height: number;
  width: number;
  height: number;
  scale_factor: number;
  active_window?: string | null;
  timestamp_ms: number;
}

export interface ControlStatusResponse {
  platform_supported: boolean;
  mode: ControlMode;
  screen_enabled: boolean;
  input_enabled: boolean;
  browser_enabled: boolean;
  can_screen: boolean;
  can_input: boolean;
  can_browser: boolean;
  kill_hotkey: string | null;
  kill_hotkey_registered: boolean;
  kill_hotkey_error: string | null;
  screenshot_max_width: number;
  screenshot_quality: number;
  overlay_enabled: boolean;
  browser_path: string | null;
  browser_cdp_port: number | null;
  is_active_recently: boolean;
  last_action_ts: number | null;
  last_capture: CaptureMeta | null;
  browser: BrowserRuntimeStatus;
}

export interface UpdateControlSettingsPayload {
  mode?: ControlMode;
  screen_enabled?: boolean;
  input_enabled?: boolean;
  browser_enabled?: boolean;
  kill_hotkey?: string;
  browser_path?: string;
  browser_cdp_port?: number | null;
  screenshot_max_width?: number;
  screenshot_quality?: number;
  overlay_enabled?: boolean;
}

export interface AppAliasEntry {
  alias: string;
  target: string;
  args: string[];
  cwd?: string | null;
}

export interface ControlAppsResponse {
  apps: AppAliasEntry[];
  path: string;
}

export interface ControlAuditEntry {
  ts_ms: number;
  action: string;
  allowed: boolean;
  detail: string;
}

export interface RemoteControlStatusResponse {
  server_id: string;
  bridge_installed: boolean;
  bridge_path: string | null;
  bridge_supports_mcp: boolean;
  node_available: boolean;
  npm_available: boolean;
  playwright_installed: boolean;
  playwright_version: string;
  mcp_config_path: string;
  mcp_config_exists: boolean;
  mcp_config_error: string | null;
  veron_pc_configured: boolean;
  veron_browser_configured: boolean;
  gemini_md_configured?: boolean;
}

export interface ProvisionControlPayload {
  enable_pc?: boolean;
  enable_browser?: boolean;
  install_playwright?: boolean;
  install_agent_instructions?: boolean;
  remove?: boolean;
}

export interface ProvisionControlResponse {
  success: boolean;
  mcp_config_path: string;
  veron_pc_configured: boolean;
  veron_browser_configured: boolean;
  playwright_installed: boolean;
  playwright_message: string | null;
  backup_path: string | null;
  agent_instructions_path?: string | null;
  message: string;
}

export async function fetchControlStatus(): Promise<ControlStatusResponse> {
  return apiJson<ControlStatusResponse>('/api/control/status', {
    errorMessage: 'Failed to fetch agent control status',
  });
}

export async function updateControlSettings(
  patch: UpdateControlSettingsPayload
): Promise<ControlStatusResponse> {
  return apiJson<ControlStatusResponse>('/api/control/settings', {
    method: 'POST',
    body: patch,
    errorMessage: 'Failed to update agent control settings',
  });
}

export async function triggerControlPanic(): Promise<ControlStatusResponse> {
  return apiJson<ControlStatusResponse>('/api/control/panic', {
    method: 'POST',
    errorMessage: 'Failed to trigger emergency stop',
  });
}

export async function fetchControlAudit(limit = 40): Promise<{ entries: ControlAuditEntry[] }> {
  return apiJson<{ entries: ControlAuditEntry[] }>(`/api/control/audit?limit=${limit}`, {
    errorMessage: 'Failed to fetch agent control audit log',
  });
}

export async function clearControlAudit(): Promise<{ success: boolean }> {
  return apiJson<{ success: boolean }>('/api/control/audit', {
    method: 'DELETE',
    errorMessage: 'Failed to clear agent control audit log',
  });
}

export async function startManagedBrowser(): Promise<BrowserRuntimeStatus> {
  return apiJson<BrowserRuntimeStatus>('/api/control/browser/start', {
    method: 'POST',
    timeoutMs: 20000,
    errorMessage: 'Failed to start managed agent browser',
  });
}

export async function stopManagedBrowser(): Promise<BrowserRuntimeStatus> {
  return apiJson<BrowserRuntimeStatus>('/api/control/browser/stop', {
    method: 'POST',
    timeoutMs: 15000,
    errorMessage: 'Failed to stop managed agent browser',
  });
}

export async function fetchServerControlStatus(
  serverId: string
): Promise<RemoteControlStatusResponse> {
  return apiJson<RemoteControlStatusResponse>(
    `/api/servers/${encodeURIComponent(serverId)}/control/status`,
    {
      timeoutMs: 20000,
      errorMessage: 'Failed to inspect remote MCP config',
    }
  );
}

export async function provisionServerControl(
  serverId: string,
  payload: ProvisionControlPayload
): Promise<ProvisionControlResponse> {
  return apiJson<ProvisionControlResponse>(
    `/api/servers/${encodeURIComponent(serverId)}/control/provision`,
    {
      method: 'POST',
      body: payload,
      timeoutMs: 180000,
      errorMessage: 'Failed to provision agent MCP config',
    }
  );
}

export async function fetchControlApps(): Promise<ControlAppsResponse> {
  return apiJson<ControlAppsResponse>('/api/control/apps', {
    errorMessage: 'Failed to fetch app aliases',
  });
}

export async function saveControlApps(apps: AppAliasEntry[]): Promise<{ ok: boolean }> {
  return apiJson<{ ok: boolean }>('/api/control/apps', {
    method: 'POST',
    body: { apps },
    errorMessage: 'Failed to save app aliases',
  });
}
