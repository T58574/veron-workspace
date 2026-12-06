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

