# Veron HTTP & WebSocket API Reference

Veron serves a local REST and WebSocket API on `http://127.0.0.1:4567` by default (configurable via `--port` / `PORT`).

## Authentication

All `/api/*` and `/ws/*` routes require the active session bearer token (unless started with `--no-auth`). Provide the token using any of:

- `Authorization: Bearer <TOKEN>` (recommended)
- `X-Veron-Token: <TOKEN>`
- Query parameter `?token=<TOKEN>` (used for WebSocket and `<img src>` capture URLs)

Token locations:
- **Local host:** `<data_dir>/session.token` (`%LOCALAPPDATA%\Veron\data\session.token` on Windows; `<exe_dir>\data\session.token` in portable mode).
- **Remote SSH host (via reverse tunnel):** `~/.veron/token` (`0600`).

Non-loopback clients receive `403 Forbidden` unless LAN sharing is enabled (`--lan` or UI toggle).

---

## System, Settings & Lifecycle

| Method | Path | Description |
| :--- | :--- | :--- |
| `GET` | `/api/system` | Returns host metadata, `version`, `data_dir`, `install_mode`, `daemon_mode`, active LAN interfaces, and runtime capabilities. |
| `POST` | `/api/system/show` | Brings the desktop GUI window to the foreground (returns `200` if a GUI is attached, `202` if running headless/detached without GUI). |
| `POST` | `/api/system/logs/open` | Opens `<data_dir>/logs/` in the OS file explorer. |
| `POST` | `/api/system/shutdown` | Saves an encrypted session snapshot, signals any attached GUI to exit, and shuts down the backend daemon cleanly. |
| `POST` | `/api/system/heartbeat` | Keeps the desktop GUI / mobile client presence updated. |
| `GET` | `/api/settings` | Fetches current `VeronSettings` (theme, shell, capture TTL, daemon/restore/updater toggles). |
| `POST` | `/api/settings` | Partially or fully updates `VeronSettings` (persisted encrypted via `StateVault`). |
| `GET` / `POST` | `/api/active` | Gets or updates the active workspace/session selection. |
| `GET` | `/api/lan` | Returns current LAN sharing state and bind addresses. |
| `POST` | `/api/lan/toggle` | Enables or disables on-demand LAN listener and access guard. |
| `GET` | `/api/reverse-tunnel` | Returns reverse SSH tunnel status. |
| `POST` | `/api/reverse-tunnel/toggle` | Starts or stops the configured reverse SSH tunnel (`-R`). |

### Detached GUI Bridge (Internal)

| Method | Path | Description |
| :--- | :--- | :--- |
| `GET` | `/api/gui-bridge/events` | NDJSON stream of `BrowserEvent` messages from a detached daemon to an attached desktop GUI process. |
| `POST` | `/api/gui-bridge/state` | Syncs native WebView browser state from the desktop GUI shell back to the detached daemon. |

---

## Auto-Updater

| Method | Path | Description |
| :--- | :--- | :--- |
| `GET` | `/api/updater/status` | Returns `UpdateStateSnapshot` (`status`, `current_version`, `latest_version`, `percent`, `downloaded_bytes`, `total_bytes`, `release_notes`, `install_mode`, `error`). |
| `POST` | `/api/updater/check` | Checks GitHub Releases `latest.json` (with Releases API fallback) for a newer semantic version. |
| `POST` | `/api/updater/download` | Starts streaming download into `<data_dir>/updates/` and verifies SHA-256 (plus Ed25519 signature when `VERON_UPDATE_PUBKEY` is embedded). |
| `POST` | `/api/updater/apply` | Snapshots active sessions, launches the installer (`/S /RESTART`) or portable self-replacer (`--apply-update`), and initiates graceful shutdown. |

---

## Terminal Sessions & WebSocket Stream

| Method | Path | Description |
| :--- | :--- | :--- |
| `GET` | `/api/sessions` | Lists active PTY sessions (`id`, `name`, `cwd`, `workspace_id`, `server_id`, `restored_command`, etc.). |
| `POST` | `/api/sessions` | Creates a new local or SSH PTY session. |
| `PATCH` | `/api/sessions/{id}` | Renames a session. |
| `DELETE` | `/api/sessions/{id}` | Closes a session and terminates its process tree. |
| `POST` | `/api/sessions/{id}/resize` | Resizes PTY dimensions (`{ "cols": 120, "rows": 36 }`). |
| `POST` | `/api/sessions/{id}/input` | Writes input bytes/text to the PTY stdin. |
| `POST` | `/api/sessions/{id}/reconnect` | Reconnects a dropped SSH session. |
| `GET` | `/api/sessions/{id}/export` | Exports the 512 KiB scrollback buffer (`?raw=1` for ANSI escape codes). |
| `POST` | `/api/sessions/{id}/dismiss-restored` | Clears the `restored_command` re-run banner on a restored session. |
| `GET` (WS) | `/ws/terminal/{id}` | Bidirectional terminal WebSocket stream; initial frame replays scrollback history. |

---

## Workspaces & File Transfers

| Method | Path | Description |
| :--- | :--- | :--- |
| `GET` / `POST` | `/api/workspaces` | Lists or creates a workspace (optionally backed by a `git worktree`). |
| `PATCH` / `DELETE` | `/api/workspaces/{id}` | Renames or removes a workspace. |
| `GET` | `/api/workspaces/{id}/files` | Lists files inside a workspace root. |
| `POST` | `/api/workspaces/{id}/files/upload` | Uploads file(s) up to 1 GiB into the workspace. |
| `GET` | `/api/workspaces/{id}/files/download` | Downloads a workspace file or archive. |
| `POST` | `/api/workspaces/{id}/files/mkdir` | Creates a directory in the workspace. |
| `DELETE` | `/api/workspaces/{id}/files/delete` | Deletes a workspace file or directory. |
| `GET` | `/api/fs/list` | Lists local (confined to `$HOME` + workspace roots) or remote SSH directory entries. |
| `POST` | `/api/fs/upload` | Uploads file(s) up to 1 GiB to local or remote FS. |
| `GET` | `/api/fs/download` | Downloads a file from local or remote FS. |
| `POST` | `/api/fs/mkdir` | Creates a directory on local or remote FS. |
| `DELETE` | `/api/fs/delete` | Deletes a path on local or remote FS. |

---

## Captures, Statistics & TTL Cleanup

| Method | Path | Description |
| :--- | :--- | :--- |
| `POST` | `/api/upload` | Uploads a screenshot (up to 50 MiB), optionally syncing to a target SSH server and recording compression savings (`original_size_bytes`). |
| `POST` | `/api/upload/batch` | Uploads multiple captures (up to 100 MiB). |
| `GET` | `/api/captures` | Returns capture directory path, file count, and total size. |
| `DELETE` | `/api/captures` | Clears all local captures. |
| `GET` | `/api/captures/list` | Lists capture metadata entries. |
| `GET` / `DELETE` | `/api/captures/file/{filename}` | Serves or deletes a single capture file. |
| `GET` | `/api/captures/stats` | Returns `CaptureStatsResponse`: totals sent, original vs stored bytes, WebP savings, auto-cleaned counts, active footprint, and 7-day daily activity. |
| `POST` | `/api/captures/cleanup` | Runs local age/size retention cleanup. |
| `POST` | `/api/captures/prune-ttl` | Runs immediate TTL cleanup locally and across configured SSH servers. |
| `POST` | `/api/captures/open` | Opens `<data_dir>/captures/` in the OS file explorer. |

---

## Remote Servers, Configs & Developer Tools

| Method | Path | Description |
| :--- | :--- | :--- |
| `GET` / `POST` | `/api/servers` | Lists or saves SSH server profiles (encrypted at rest). |
| `DELETE` | `/api/servers/{id}` | Removes a server profile. |
| `POST` | `/api/servers/{id}/connect` | Opens an SSH terminal session for the server. |
| `POST` | `/api/servers/{id}/setup-key` | Deploys Veron's Ed25519 public key to the server's `authorized_keys`. |
| `GET` | `/api/servers/ssh-key` | Returns Veron's Ed25519 public key. |
| `POST` | `/api/servers/{id}/sync-captures` | Syncs local captures to the server. |
| `POST` | `/api/servers/{id}/clear-captures` | Clears remote captures on the server. |
| `GET` / `POST` | `/api/servers/{id}/bridge/{status,install,restart,logs}` | Inspects, installs, restarts, or reads logs for `veron-bridge` on a remote Linux host. |
| `GET` / `POST` / `DELETE` | `/api/configs`, `/api/configs/{id}` | Manages pinned local/remote config entries. |
| `GET` / `PUT` | `/api/configs/{id}/content` | Reads or saves a pinned config file (up to 4 MiB). |
| `POST` | `/api/configs/{id}/restart` | Restarts the systemd service associated with a pinned config. |
| `POST` | `/api/exec` | Executes a single bounded non-interactive command (see [docs/EXEC_API.md](EXEC_API.md)). |
| `GET` | `/api/ports` | Lists active listening TCP ports mapped to session process trees. |
| `POST` | `/api/open-url` | Opens a URL in the host default browser. |
| `GET` / `POST` | `/api/clipboard` | Reads or sets host clipboard text. |
| `GET` | `/api/clipboard/image` | Captures current clipboard image as PNG/WebP. |

---

## Embedded Native Browser

| Method | Path | Description |
| :--- | :--- | :--- |
| `POST` | `/api/browser/native/{show,hide,bounds,navigate,action}` | Controls the native child WebView2 browser panel (works in both standalone and detached daemon modes via the GUI bridge). |
| `GET` | `/api/browser/native/state` | Returns current URL, tab state, loading state, and visibility. |
| `POST` | `/api/browser/downloads/open` | Opens `<data_dir>/downloads/` in the OS file explorer. |
| `POST` | `/api/browser/open` | Launches an external companion browser profile. |

### Antigravity CLI (`agy 1.6.0+`)

| Method | Endpoint | Description |
| :--- | :--- | :--- |
| `POST` | `/api/agy/theme/sync` | Writes the active Veron palette to `~/.gemini/antigravity-cli/themes/veron.json` locally and per SSH user (`0600` settings update when `set_active_scheme: true`). |
| `GET` | `/api/agy/hub/status` | Checks whether a managed `agy --hub` tunnel/process is active for `server_id` (or local when omitted). |
| `POST` | `/api/agy/hub/start` | Starts or reuses a per-UID isolated `agy --hub` instance (`0600` token state) and opens a local SSH `-L` forward returning `http://localhost:<local_port>/#t=<token>`. |
| `POST` | `/api/agy/hub/stop` | Stops the local SSH `-L` forward and terminates that user's managed `agy --hub` process. |
