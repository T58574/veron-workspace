export interface SessionInfo {
  id: string;
  name: string;
  shell: string;
  cwd: string;
  workspace_id: string;
  server_id?: string | null;
  owner_id?: string;
  created_at: number;
  is_alive: boolean;
  pid?: number;
  active_process?: string;
  status?: 'idle' | 'busy' | 'completed' | 'failed';
  /** The exit code of a session that has ended; null while it runs. */
  exit_code?: number | null;
  /** Command running before session snapshot restore, offered for 1-click re-run. */
  restored_command?: string | null;
}

export interface Workspace {
  id: string;
  name: string;
  path: string;
  kind?: 'antigravity' | 'terminal';
  branch?: string;
  owner_id?: string;
}

export interface ShellOption {
  name: string;
  cmd: string;
  icon: string;
}

export interface NetworkInterface {
  name: string;
  ip: string;
}

export interface SystemInfo {
  local_ip: string;
  port: number;
  lan_url: string;
  hostname: string;
  available_shells: ShellOption[];
  interfaces?: NetworkInterface[];
  active_workspace_id?: string;
  active_session_id?: string;
  version?: string;
  data_dir?: string;
  install_mode?: 'installer' | 'portable';
  daemon_mode?: boolean;
}

export interface CapturesInfo {
  count: number;
  size_bytes: number;
  size_formatted: string;
  captures_dir?: string;
}

export type CapturePathFormat = 'absolute' | 'relative' | 'markdown';

export interface CleanupCapturesResult {
  deleted_count: number;
  freed_bytes: number;
  remaining_count: number;
  remaining_size: number;
}

export type LayoutMode = 1 | 2 | 3 | 4 | 5 | 6;

export interface VeronSettings {
  default_cwd?: string | null;
  theme_id?: string | null;
  theme_mode?: 'dark' | 'light' | null;
  custom_accent?: string | null;
  reverse_tunnel_enabled?: boolean;
  capture_ttl_hours?: number;
  capture_auto_clean_remote?: boolean;
  daemon_mode_enabled?: boolean;
  restore_sessions_on_startup?: boolean;
  auto_check_updates?: boolean;
  control_mode?: 'off' | 'observe' | 'full';
  control_screen_enabled?: boolean;
  control_input_enabled?: boolean;
  control_browser_enabled?: boolean;
  control_kill_hotkey?: string | null;
  control_browser_path?: string | null;
  control_browser_cdp_port?: number | null;
  control_screenshot_max_width?: number;
  control_screenshot_quality?: number;
  voice_enabled?: boolean;
  voice_hotkey?: string | null;
  voice_language?: string;
  voice_model_pack?: string;
  voice_device?: string | null;
  voice_overlay_enabled?: boolean;
}

export interface CaptureDailyStat {
  date: string;
  sent: number;
  saved_bytes: number;
}

export interface CaptureStatsResponse {
  total_sent: number;
  total_remote_sent: number;
  total_original_bytes: number;
  total_optimized_bytes: number;
  total_saved_bytes: number;
  local_cleaned_count: number;
  local_cleaned_bytes: number;
  remote_cleaned_count: number;
  remote_cleaned_bytes: number;
  last_cleanup_ts?: number | null;
  daily: CaptureDailyStat[];
  current_count: number;
  current_size_bytes: number;
  captures_dir: string;
  capture_ttl_hours: number;
  capture_auto_clean_remote: boolean;
}

export type UpdateStatusKind =
  | 'idle'
  | 'checking'
  | 'up_to_date'
  | 'available'
  | 'downloading'
  | 'verifying'
  | 'ready'
  | 'installing'
  | 'error';

export interface UpdateStateSnapshot {
  status: UpdateStatusKind;
  current_version: string;
  latest_version?: string | null;
  release_notes?: string | null;
  pub_date?: string | null;
  download_url?: string | null;
  expected_sha256?: string | null;
  signature?: string | null;
  downloaded_bytes: number;
  total_bytes: number;
  percent: number;
  ready_path?: string | null;
  install_mode: 'installer' | 'portable';
  error?: string | null;
  last_checked_ts?: number | null;
}

export interface RemoteServer {
  id: string;
  name: string;
  host: string;
  port: number;
  user: string;
  key_path?: string;
  default_cwd?: string;
  reverse_tunnel: boolean;
  reverse_port?: number;
  forward_ports: number[];
  init_cmd?: string;
}

export type ConfigFormat =
  | 'auto'
  | 'markdown'
  | 'json'
  | 'yaml'
  | 'toml'
  | 'dotenv'
  | 'shell'
  | 'text';

export interface NamedConfig {
  id: string;
  name: string;
  server_id?: string | null;
  path: string;
  format: ConfigFormat | string;
  is_secret: boolean;
  restart_service?: string | null;
  restart_user_unit: boolean;
  description?: string | null;
}

export interface ConfigContentResponse {
  content: string;
  sha256: string;
  size: number;
  exists: boolean;
  resolved_path: string;
  mode?: string | null;
}

export interface SaveConfigContentResponse {
  sha256: string;
  size: number;
  resolved_path: string;
  backup_path?: string | null;
}

export interface RestartServiceResponse {
  success: boolean;
  service: string;
  exit_code: number;
  stdout: string;
  stderr: string;
}

