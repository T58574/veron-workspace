# Veron One-Shot Exec API (`POST /api/exec`)

`POST /api/exec` executes a single non-interactive shell command on the host machine running Veron and returns structured JSON (`stdout`, `stderr`, `exit_code`, `duration_ms`) in one HTTP request.

It is designed for remote agents (such as `veron-bridge` over Veron's built-in reverse SSH tunnel `-R 127.0.0.1:4567:127.0.0.1:4567`) to inspect state or launch desktop applications without opening temporary PTY tabs or polling `/api/sessions/:id/export`.

## Security & Lifecycle

- **Session-bound availability**: Over the reverse SSH tunnel, `127.0.0.1:4567` exists only while Veron is open and connected. Closing Veron immediately closes remote access.
- **Authentication**: Protected by Veron's `auth_middleware`. Requests must include `Authorization: Bearer <VERON_TOKEN>` (or `X-Veron-Token` / `?token=`).
- **Automatic token sync**: When Veron opens an SSH session with `VERON_TOKEN`, it writes the active token to `~/.veron/token` (`umask 077`, permissions `600`) on the remote host so background services can read the fresh token after each Veron restart.
- **Loopback guard**: Protected by `lan_guard` (loopback-only unless LAN sharing is explicitly enabled).
- **Bounded execution**: Timeouts are clamped to `500ms..120000ms` (default `15000ms`), child processes use `kill_on_drop(true)`, and `stdout`/`stderr` are truncated at `256 KiB` each.

## Request Format

**Endpoint**: `POST /api/exec`  
**Headers**:
- `Content-Type: application/json`
- `Authorization: Bearer <VERON_TOKEN>`

**JSON Body**:

| Field | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `command` | `string` | Yes | — | Command string to execute (must be non-empty). |
| `shell` | `string` | No | `powershell` (Windows) / `bash` (Unix) | One of `powershell`, `pwsh`, `cmd`, `bash`, `sh`. |
| `cwd` | `string` | No | Veron process cwd | Optional working directory on the host. |
| `timeout_ms` | `integer` | No | `15000` | Execution timeout in milliseconds (`500` to `120000`). |

### Windows PowerShell behavior

When `shell` is `powershell` (default on Windows) or `pwsh`:
- Veron prepends `[Console]::OutputEncoding = [System.Text.Encoding]::UTF8;` and passes the script via UTF-16LE Base64 (`-NoProfile -NonInteractive -ExecutionPolicy Bypass -EncodedCommand`).
- Spawns with `CREATE_NO_WINDOW` (`0x08000000`) so no console window flashes on the desktop.
- Because Veron runs inside the interactive desktop session (Session 1), `Start-Process` launches GUI apps directly on the user's desktop.

## Response Format

**JSON Body**:

| Field | Type | Description |
| :--- | :--- | :--- |
| `ok` | `boolean` | `true` if the process exited with status code `0`. |
| `exit_code` | `integer \| null` | Process exit code, or `null` if terminated/timed out. |
| `stdout` | `string` | Captured standard output (UTF-8, max `256 KiB`). |
| `stderr` | `string` | Captured standard error (UTF-8, max `256 KiB`). |
| `timed_out` | `boolean` | `true` when execution exceeded `timeout_ms`. |
| `duration_ms` | `integer` | Wall-clock execution time in milliseconds. |

**HTTP Status Codes**:
- `200 OK`: Command finished (check `ok` and `exit_code` for non-zero exits).
- `400 Bad Request`: Empty `command` or unsupported `shell`.
- `401 Unauthorized`: Missing or invalid `VERON_TOKEN`.
- `408 Request Timeout`: Command exceeded `timeout_ms` (`timed_out: true`).
- `500 Internal Server Error`: Failed to spawn the requested shell.

## Examples

### Run PowerShell on Windows over the reverse tunnel

```bash
curl -sS -X POST "http://127.0.0.1:4567/api/exec" \
  -H "Authorization: Bearer $(cat ~/.veron/token)" \
  -H "Content-Type: application/json" \
  -d '{"command":"whoami; $env:COMPUTERNAME","timeout_ms":10000}'
```

Example response:

```json
{
  "ok": true,
  "exit_code": 0,
  "stdout": "home-pc\\user\r\nHOME-PC\r\n",
  "stderr": "",
  "timed_out": false,
  "duration_ms": 148
}
```

### Launch a desktop application on Windows

```bash
curl -sS -X POST "http://127.0.0.1:4567/api/exec" \
  -H "Authorization: Bearer $(cat ~/.veron/token)" \
  -H "Content-Type: application/json" \
  -d '{"command":"Start-Process notepad.exe"}'
```
