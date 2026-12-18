//! Antigravity CLI (`agy 1.6.0+`) integrations:
//! 1. Live theme sync (`~/.gemini/antigravity-cli/themes/veron.json`, locally and per SSH user).
//! 2. Per-user isolated `agy --hub` launcher + local SSH `-L` forward for the built-in browser.

use crate::remote_exec::run_remote_python;
use crate::server::{AppState, VeronError};
use crate::session::RemoteServer;
use axum::{
    extract::{Query, State},
    Json,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tracing::info;

const MAX_THEME_JSON_BYTES: usize = 32 * 1024;
const VERON_THEME_FILE: &str = "veron.json";
const VERON_THEME_NAME: &str = "veron";

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

/* ========================================================================= */
/*  1. Live Theme Sync (Veron -> AGY)                                        */
/* ========================================================================= */

#[derive(Debug, Deserialize)]
pub struct AgyThemeSyncPayload {
    pub theme_json: serde_json::Value,
    #[serde(default)]
    pub set_active_scheme: bool,
    #[serde(default = "default_true")]
    pub sync_local: bool,
    #[serde(default = "default_true")]
    pub sync_servers: bool,
    #[serde(default)]
    pub server_ids: Option<Vec<String>>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize)]
pub struct AgyThemeTargetResult {
    pub ok: bool,
    pub skipped: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgyThemeServerResult {
    pub server_id: String,
    pub server_name: String,
    pub ok: bool,
    pub skipped: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AgyThemeSyncResponse {
    pub local: Option<AgyThemeTargetResult>,
    pub servers: Vec<AgyThemeServerResult>,
    pub synced_count: usize,
}

fn is_valid_hex_color(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    if !(bytes.len() == 4 || bytes.len() == 7) || bytes[0] != b'#' {
        return false;
    }
    bytes[1..].iter().all(|b| b.is_ascii_hexdigit())
}

/// Validates the native AGY CLI theme JSON payload before writing it anywhere.
pub fn validate_agy_theme_json(value: &serde_json::Value) -> Result<String, String> {
    let obj = value
        .as_object()
        .ok_or_else(|| "theme_json must be a JSON object".to_string())?;

    let name = obj
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "theme_json.name must be a non-empty string".to_string())?;
    if name.len() > 64
        || name
            .chars()
            .any(|c| c.is_control() || c == '/' || c == '\\')
    {
        return Err("theme_json.name contains invalid characters".to_string());
    }

    let base = obj
        .get("base")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "theme_json.base must be \"dark\" or \"light\"".to_string())?;
    if base != "dark" && base != "light" {
        return Err("theme_json.base must be \"dark\" or \"light\"".to_string());
    }

    let colors = obj
        .get("colors")
        .and_then(|v| v.as_object())
        .ok_or_else(|| "theme_json.colors must be an object".to_string())?;
    if colors.is_empty() || colors.len() > 64 {
        return Err("theme_json.colors has invalid entry count".to_string());
    }
    for (key, val) in colors {
        if key.is_empty() || key.len() > 32 || !key.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(format!("Invalid color token key: {}", key));
        }
        let hex = val
            .as_str()
            .ok_or_else(|| format!("Color token '{}' must be a string", key))?;
        if !is_valid_hex_color(hex) {
            return Err(format!(
                "Color token '{}' is not a valid #rrggbb hex color",
                key
            ));
        }
    }

    let serialized = serde_json::to_string_pretty(value)
        .map_err(|e| format!("Failed to serialize theme JSON: {}", e))?;
    if serialized.len() > MAX_THEME_JSON_BYTES {
        return Err("theme_json exceeds size limit".to_string());
    }
    Ok(format!("{}\n", serialized))
}

fn local_home_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("HOME").map(PathBuf::from)
    }
}

fn write_file_atomic(path: &Path, content: &[u8], owner_only: bool) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory: {}", e))?;
    }
    let tmp = path.with_extension("json.veron.tmp");
    {
        let mut f = std::fs::File::create(&tmp)
            .map_err(|e| format!("Failed to create temp file: {}", e))?;
        #[cfg(unix)]
        if owner_only {
            use std::os::unix::fs::PermissionsExt;
            let _ = f.set_permissions(std::fs::Permissions::from_mode(0o600));
        }
        f.write_all(content)
            .map_err(|e| format!("Failed to write temp file: {}", e))?;
        let _ = f.sync_all();
    }
    let _ = owner_only;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Failed to replace file: {}", e)
    })
}

fn sync_local_agy_theme(theme_text: &str, set_active_scheme: bool) -> AgyThemeTargetResult {
    let Some(home) = local_home_dir() else {
        return AgyThemeTargetResult {
            ok: false,
            skipped: true,
            reason: Some("no_home_dir".to_string()),
            error: None,
        };
    };

    let cli_dir = home.join(".gemini").join("antigravity-cli");
    if !cli_dir.is_dir() {
        return AgyThemeTargetResult {
            ok: false,
            skipped: true,
            reason: Some("agy_not_installed".to_string()),
            error: None,
        };
    }

    let theme_path = cli_dir.join("themes").join(VERON_THEME_FILE);
    if let Err(err) = write_file_atomic(&theme_path, theme_text.as_bytes(), false) {
        return AgyThemeTargetResult {
            ok: false,
            skipped: false,
            reason: None,
            error: Some(err),
        };
    }

    if set_active_scheme {
        let settings_path = cli_dir.join("settings.json");
        let mut settings: serde_json::Value = if settings_path.is_file() {
            match std::fs::read_to_string(&settings_path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
            {
                Some(serde_json::Value::Object(map)) => serde_json::Value::Object(map),
                _ => serde_json::json!({}),
            }
        } else {
            serde_json::json!({})
        };

        if let Some(map) = settings.as_object_mut() {
            map.insert(
                "colorScheme".to_string(),
                serde_json::Value::String(VERON_THEME_NAME.to_string()),
            );
        }
        if let Ok(pretty) = serde_json::to_string_pretty(&settings) {
            let content = format!("{}\n", pretty);
            if let Err(err) = write_file_atomic(&settings_path, content.as_bytes(), true) {
                return AgyThemeTargetResult {
                    ok: false,
                    skipped: false,
                    reason: None,
                    error: Some(err),
                };
            }
        }
    }

    AgyThemeTargetResult {
        ok: true,
        skipped: false,
        reason: None,
        error: None,
    }
}

const REMOTE_THEME_SYNC_SCRIPT: &str = r#"
import json, os, sys

try:
    payload = json.loads(sys.stdin.read())
    theme = payload["theme"]
    set_active = bool(payload.get("set_active_scheme", False))
except Exception as e:
    print(json.dumps({"ok": False, "skipped": False, "error": f"bad payload: {e}"}))
    sys.exit(0)

cli_dir = os.path.expanduser("~/.gemini/antigravity-cli")
if not os.path.isdir(cli_dir):
    print(json.dumps({"ok": False, "skipped": True, "reason": "agy_not_installed"}))
    sys.exit(0)

try:
    themes_dir = os.path.join(cli_dir, "themes")
    os.makedirs(themes_dir, exist_ok=True)
    theme_path = os.path.join(themes_dir, "veron.json")
    tmp_path = theme_path + ".veron.tmp"
    with open(tmp_path, "w", encoding="utf-8") as f:
        json.dump(theme, f, indent=2)
        f.write("\n")
    os.replace(tmp_path, theme_path)

    if set_active:
        settings_path = os.path.join(cli_dir, "settings.json")
        settings = {}
        if os.path.isfile(settings_path):
            try:
                with open(settings_path, "r", encoding="utf-8") as f:
                    parsed = json.load(f)
                    if isinstance(parsed, dict):
                        settings = parsed
            except Exception:
                settings = {}
        settings["colorScheme"] = "veron"
        tmp_s = settings_path + ".veron.tmp"
        fd = os.open(tmp_s, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            json.dump(settings, f, indent=2)
            f.write("\n")
        os.replace(tmp_s, settings_path)

    print(json.dumps({"ok": True, "skipped": False}))
except Exception as e:
    print(json.dumps({"ok": False, "skipped": False, "error": str(e)}))
"#;

fn sync_remote_agy_theme(server: &RemoteServer, stdin_payload: &[u8]) -> AgyThemeServerResult {
    let base_err = |msg: String| AgyThemeServerResult {
        server_id: server.id.clone(),
        server_name: server.name.clone(),
        ok: false,
        skipped: false,
        reason: None,
        error: Some(msg),
    };

    if let Err(err) = crate::ssh::SshOptions::validate_server(server) {
        return base_err(err);
    }

    let output = match run_remote_python(server, REMOTE_THEME_SYNC_SCRIPT, Some(stdin_payload)) {
        Ok(out) => out,
        Err(err) => return base_err(err),
    };

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&stdout) {
        return AgyThemeServerResult {
            server_id: server.id.clone(),
            server_name: server.name.clone(),
            ok: parsed.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
            skipped: parsed
                .get("skipped")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            reason: parsed
                .get("reason")
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned),
            error: parsed
                .get("error")
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned),
        };
    }

    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    base_err(if stderr.is_empty() {
        format!("SSH exited with status {}", output.status)
    } else {
        stderr
    })
}

pub async fn sync_agy_theme_handler(
    State(state): State<AppState>,
    Json(payload): Json<AgyThemeSyncPayload>,
) -> Result<Json<AgyThemeSyncResponse>, VeronError> {
    let theme_text =
        validate_agy_theme_json(&payload.theme_json).map_err(VeronError::bad_request)?;
    let set_active = payload.set_active_scheme;

    let local_res = if payload.sync_local {
        let text_clone = theme_text.clone();
        let res =
            tokio::task::spawn_blocking(move || sync_local_agy_theme(&text_clone, set_active))
                .await
                .map_err(|e| VeronError::internal(format!("Local theme sync failed: {}", e)))?;
        Some(res)
    } else {
        None
    };

    let mut server_results = Vec::new();
    if payload.sync_servers {
        let all_servers = state.manager.get_servers();
        let filter_set: Option<HashSet<String>> =
            payload.server_ids.map(|ids| ids.into_iter().collect());

        // Deduplicate by (host, port, username) so two profiles for the same Linux
        // user on the same host sync once, while two DIFFERENT Linux users on the
        // same host each get their own isolated ~/.gemini/antigravity-cli/themes/veron.json.
        let mut seen_targets = HashSet::new();
        let mut targets = Vec::new();
        for srv in all_servers {
            if let Some(ref allow) = filter_set {
                if !allow.contains(&srv.id) {
                    continue;
                }
            }
            let dedup_key = (
                srv.host.trim().to_ascii_lowercase(),
                srv.port,
                srv.user.trim().to_string(),
            );
            if seen_targets.insert(dedup_key) {
                targets.push(srv);
            }
        }

        let stdin_bytes = serde_json::to_vec(&serde_json::json!({
            "theme": payload.theme_json,
            "set_active_scheme": set_active,
        }))
        .map_err(|e| VeronError::internal(format!("Failed to encode sync payload: {}", e)))?;

        let mut join_set = tokio::task::JoinSet::new();
        for srv in targets {
            let bytes = stdin_bytes.clone();
            join_set.spawn_blocking(move || sync_remote_agy_theme(&srv, &bytes));
        }

        while let Some(res) = join_set.join_next().await {
            if let Ok(item) = res {
                server_results.push(item);
            }
        }
    }

    let synced_count = usize::from(local_res.as_ref().is_some_and(|r| r.ok))
        + server_results.iter().filter(|r| r.ok).count();

    Ok(Json(AgyThemeSyncResponse {
        local: local_res,
        servers: server_results,
        synced_count,
    }))
}

/* ========================================================================= */
/*  2. Per-User Isolated AGY Hub (`agy --hub`) + Local SSH `-L` Forward      */
/* ========================================================================= */

#[derive(Debug, Deserialize, Default)]
pub struct AgyHubQuery {
    #[serde(default)]
    pub server_id: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
pub struct AgyHubStartPayload {
    #[serde(default)]
    pub server_id: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
pub struct AgyHubStopPayload {
    #[serde(default)]
    pub server_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgyHubStatusResponse {
    pub running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub reused: bool,
}

struct ManagedHubForward {
    local_port: u16,
    remote_port: u16,
    remote_pid: Option<u32>,
    url: String,
    child: std::process::Child,
}

type HubPool = Arc<Mutex<HashMap<String, ManagedHubForward>>>;

static HUB_POOL: OnceLock<HubPool> = OnceLock::new();

fn hub_pool() -> &'static HubPool {
    HUB_POOL.get_or_init(|| Arc::new(Mutex::new(HashMap::new())))
}

fn pool_key(server_id: Option<&str>) -> String {
    match server_id {
        Some(id) if !id.trim().is_empty() => format!("srv:{}", id.trim()),
        _ => "local".to_string(),
    }
}

fn kill_process_tree(child: &mut std::process::Child) {
    #[cfg(target_os = "windows")]
    {
        let pid = child.id();
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(crate::pty::CREATE_NO_WINDOW)
            .output();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = child.kill();
    }
    let _ = child.wait();
}

fn pick_local_port(preferred: Option<u16>) -> Option<u16> {
    if let Some(p) = preferred {
        if p >= 1024 && TcpListener::bind(("127.0.0.1", p)).is_ok() {
            return Some(p);
        }
    }
    let listener = TcpListener::bind("127.0.0.1:0").ok()?;
    let port = listener.local_addr().ok()?.port();
    drop(listener);
    Some(port)
}

fn is_tcp_port_open(port: u16) -> bool {
    TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_millis(250),
    )
    .is_ok()
}

/// Extracts `http://localhost:<port>/#t=<token>` (or `127.0.0.1`) from `agy --hub` output.
pub fn extract_hub_url(text: &str) -> Option<String> {
    for token in text.split_whitespace() {
        let cleaned =
            token.trim_matches(|c: char| c == '`' || c == '\'' || c == '"' || c == ',' || c == '.');
        let is_local =
            cleaned.starts_with("http://localhost:") || cleaned.starts_with("http://127.0.0.1:");
        if is_local && cleaned.contains("/#t=") {
            return Some(cleaned.to_string());
        }
    }
    None
}

/// Rewrites `http://localhost:<remote_port>/#t=<token>` to use `local_port`.
pub fn rewrite_hub_url_port(raw_url: &str, local_port: u16) -> String {
    if let Some(hash_idx) = raw_url.find("/#t=") {
        let suffix = &raw_url[hash_idx..];
        return format!("http://localhost:{}{}", local_port, suffix);
    }
    format!("http://localhost:{}/", local_port)
}

const REMOTE_HUB_START_SCRIPT: &str = r#"
import json, os, re, shutil, socket, subprocess, sys, time

cli_dir = os.path.expanduser("~/.gemini/antigravity-cli")
daemon_dir = os.path.join(cli_dir, "daemon")
os.makedirs(daemon_dir, mode=0o700, exist_ok=True)
try:
    os.chmod(daemon_dir, 0o700)
except Exception:
    pass

state_path = os.path.join(daemon_dir, "veron-hub.json")
log_path = os.path.join(daemon_dir, "veron-hub.log")

def port_open(port):
    try:
        with socket.create_connection(("127.0.0.1", int(port)), timeout=0.35):
            return True
    except OSError:
        return False

def pid_is_agy(pid):
    try:
        os.kill(int(pid), 0)
    except OSError:
        return False
    cmdline_path = f"/proc/{int(pid)}/cmdline"
    if os.path.exists(cmdline_path):
        try:
            raw = open(cmdline_path, "rb").read()
            if b"agy" not in raw:
                return False
        except Exception:
            pass
    return True

# 1. Reuse existing per-user hub if still alive and listening
if os.path.isfile(state_path):
    try:
        st = json.load(open(state_path, "r", encoding="utf-8"))
        pid = int(st.get("pid", 0))
        port = int(st.get("port", 0))
        url = str(st.get("url", ""))
        if pid > 0 and port > 0 and url and pid_is_agy(pid) and port_open(port):
            print(json.dumps({"ok": True, "reused": True, "pid": pid, "port": port, "url": url}))
            sys.exit(0)
    except Exception:
        pass

# 2. Locate agy binary
agy_bin = shutil.which("agy")
if not agy_bin:
    for cand in [
        os.path.expanduser("~/.local/bin/agy"),
        "/usr/local/bin/agy",
        "/usr/bin/agy",
    ]:
        if os.path.isfile(cand) and os.access(cand, os.X_OK):
            agy_bin = cand
            break

if not agy_bin:
    print(json.dumps({"ok": False, "error": "agy CLI not found on remote server"}))
    sys.exit(0)

# 3. Pick a free loopback port isolated per UID so two Linux users never collide
def pick_free_port():
    uid = os.getuid() if hasattr(os, "getuid") else 1000
    base = 4400 + ((uid * 7) % 1000)
    for cand in range(base, base + 40):
        s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        try:
            s.bind(("127.0.0.1", cand))
            s.close()
            return cand
        except OSError:
            s.close()
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p

port = pick_free_port()

# 4. Launch detached agy --hub with owner-only log file (contains sign-in token)
log_fd = os.open(log_path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
try:
    os.chmod(log_path, 0o600)
except Exception:
    pass

env = os.environ.copy()
env.setdefault("HOME", os.path.expanduser("~"))
proc = subprocess.Popen(
    [agy_bin, "--hub", "--hub-port", str(port)],
    stdin=subprocess.DEVNULL,
    stdout=log_fd,
    stderr=subprocess.STDOUT,
    start_new_session=True,
    env=env,
)
os.close(log_fd)

url_re = re.compile(r"https?://(?:localhost|127\.0\.0\.1):\d+/#t=[A-Za-z0-9_-]+")
found_url = None
deadline = time.time() + 12.0
while time.time() < deadline:
    try:
        txt = open(log_path, "r", encoding="utf-8", errors="ignore").read()
    except Exception:
        txt = ""
    m = url_re.search(txt)
    if m and port_open(port):
        found_url = m.group(0)
        break
    if proc.poll() is not None:
        snippet = " ".join(txt.strip().splitlines()[-4:])[:240]
        print(json.dumps({"ok": False, "error": snippet or f"agy --hub exited with code {proc.returncode}"}))
        sys.exit(0)
    time.sleep(0.2)

if not found_url:
    try:
        proc.terminate()
    except Exception:
        pass
    print(json.dumps({"ok": False, "error": "Timed out waiting for agy --hub startup URL (requires agy >= 1.6.0)"}))
    sys.exit(0)

tmp_state = state_path + ".tmp"
fd = os.open(tmp_state, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
with os.fdopen(fd, "w", encoding="utf-8") as f:
    json.dump({"pid": proc.pid, "port": port, "url": found_url}, f)
os.replace(tmp_state, state_path)

print(json.dumps({"ok": True, "reused": False, "pid": proc.pid, "port": port, "url": found_url}))
"#;

const REMOTE_HUB_STOP_SCRIPT: &str = r#"
import json, os, signal

state_path = os.path.expanduser("~/.gemini/antigravity-cli/daemon/veron-hub.json")
stopped = False
if os.path.isfile(state_path):
    try:
        st = json.load(open(state_path, "r", encoding="utf-8"))
        pid = int(st.get("pid", 0))
        if pid > 0:
            cmdline_path = f"/proc/{pid}/cmdline"
            is_agy = True
            if os.path.exists(cmdline_path):
                try:
                    is_agy = b"agy" in open(cmdline_path, "rb").read()
                except Exception:
                    is_agy = False
            if is_agy:
                try:
                    os.kill(pid, signal.SIGTERM)
                    stopped = True
                except OSError:
                    pass
    except Exception:
        pass
    try:
        os.remove(state_path)
    except OSError:
        pass

print(json.dumps({"ok": True, "stopped": stopped}))
"#;

fn ensure_remote_hub_blocking(server: &RemoteServer) -> Result<AgyHubStatusResponse, String> {
    crate::ssh::SshOptions::validate_server(server)?;
    let key = pool_key(Some(&server.id));

    // Fast path: reuse existing live local SSH -L forward if both process & port are alive.
    {
        let mut pool = hub_pool().lock();
        if let Some(entry) = pool.get_mut(&key) {
            if entry.child.try_wait().ok().flatten().is_none() && is_tcp_port_open(entry.local_port)
            {
                return Ok(AgyHubStatusResponse {
                    running: true,
                    server_id: Some(server.id.clone()),
                    local_port: Some(entry.local_port),
                    remote_port: Some(entry.remote_port),
                    pid: entry.remote_pid,
                    url: Some(entry.url.clone()),
                    reused: true,
                });
            }
            if let Some(mut stale) = pool.remove(&key) {
                kill_process_tree(&mut stale.child);
            }
        }
    }

    // 1. Start or reuse the remote user's isolated `agy --hub` process.
    let output = run_remote_python(server, REMOTE_HUB_START_SCRIPT, None)?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let parsed: serde_json::Value = serde_json::from_str(&stdout).map_err(|_| {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if stderr.is_empty() {
            format!("Unexpected remote agy --hub output: {}", stdout)
        } else {
            stderr
        }
    })?;

    if !parsed.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        let msg = parsed
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Failed to start remote agy --hub");
        return Err(msg.to_string());
    }

    let remote_port = parsed
        .get("port")
        .and_then(|v| v.as_u64())
        .and_then(|v| u16::try_from(v).ok())
        .ok_or_else(|| "Missing remote port in agy --hub response".to_string())?;
    let remote_pid = parsed
        .get("pid")
        .and_then(|v| v.as_u64())
        .and_then(|v| u32::try_from(v).ok());
    let remote_url = parsed
        .get("url")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Missing startup URL in agy --hub response".to_string())?;
    let reused = parsed
        .get("reused")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    // 2. Establish a dedicated local SSH `-L` forward so WebView2 reaches the remote loopback
    //    directly (Chromium bypasses SOCKS5 proxies for localhost/127.0.0.1).
    let local_port = pick_local_port(Some(remote_port))
        .ok_or_else(|| "No free local TCP port available for AGY Hub tunnel".to_string())?;

    let mut cmd =
        crate::ssh::SshOptions::local_forward(local_port, remote_port).base_command(server);
    cmd.stdin(std::process::Stdio::null());
    cmd.stdout(std::process::Stdio::null());
    cmd.stderr(std::process::Stdio::null());

    #[cfg(target_os = "windows")]
    cmd.creation_flags(crate::pty::CREATE_NO_WINDOW);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start SSH forward for AGY Hub: {}", e))?;

    let deadline = Instant::now() + Duration::from_secs(8);
    let mut ready = false;
    while Instant::now() < deadline {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!(
                "SSH port forward for AGY Hub exited early (status: {})",
                status
            ));
        }
        if is_tcp_port_open(local_port) {
            ready = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(120));
    }

    if !ready {
        kill_process_tree(&mut child);
        return Err("Timed out waiting for AGY Hub SSH tunnel".to_string());
    }

    let local_url = rewrite_hub_url_port(remote_url, local_port);
    info!(
        "AGY Hub tunnel ready for server '{}' (local 127.0.0.1:{} -> remote 127.0.0.1:{})",
        server.name, local_port, remote_port
    );

    let mut pool = hub_pool().lock();
    if let Some(mut old) = pool.insert(
        key,
        ManagedHubForward {
            local_port,
            remote_port,
            remote_pid,
            url: local_url.clone(),
            child,
        },
    ) {
        kill_process_tree(&mut old.child);
    }

    Ok(AgyHubStatusResponse {
        running: true,
        server_id: Some(server.id.clone()),
        local_port: Some(local_port),
        remote_port: Some(remote_port),
        pid: remote_pid,
        url: Some(local_url),
        reused,
    })
}

fn ensure_local_hub_blocking() -> Result<AgyHubStatusResponse, String> {
    let key = pool_key(None);

    {
        let mut pool = hub_pool().lock();
        if let Some(entry) = pool.get_mut(&key) {
            if entry.child.try_wait().ok().flatten().is_none() && is_tcp_port_open(entry.local_port)
            {
                return Ok(AgyHubStatusResponse {
                    running: true,
                    server_id: None,
                    local_port: Some(entry.local_port),
                    remote_port: Some(entry.remote_port),
                    pid: entry.remote_pid,
                    url: Some(entry.url.clone()),
                    reused: true,
                });
            }
            if let Some(mut stale) = pool.remove(&key) {
                kill_process_tree(&mut stale.child);
            }
        }
    }

    let port = pick_local_port(Some(4400))
        .ok_or_else(|| "No free local TCP port available for AGY Hub".to_string())?;

    let home =
        local_home_dir().ok_or_else(|| "Could not determine local home directory".to_string())?;
    let daemon_dir = home.join(".gemini").join("antigravity-cli").join("daemon");
    std::fs::create_dir_all(&daemon_dir)
        .map_err(|e| format!("Failed to prepare agy daemon dir: {}", e))?;
    let log_path = daemon_dir.join("veron-local-hub.log");

    let log_file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&log_path)
        .map_err(|e| format!("Failed to create AGY Hub log file: {}", e))?;
    let log_err = log_file
        .try_clone()
        .map_err(|e| format!("Failed to clone AGY Hub log handle: {}", e))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&log_path, std::fs::Permissions::from_mode(0o600));
    }

    let agy_bin = if cfg!(target_os = "windows") {
        "agy.exe"
    } else {
        "agy"
    };

    let mut cmd = std::process::Command::new(agy_bin);
    cmd.args(["--hub", "--hub-port", &port.to_string()]);
    cmd.stdin(std::process::Stdio::null());
    cmd.stdout(std::process::Stdio::from(log_file));
    cmd.stderr(std::process::Stdio::from(log_err));

    #[cfg(target_os = "windows")]
    cmd.creation_flags(crate::pty::CREATE_NO_WINDOW);

    let mut child = cmd.spawn().map_err(|e| {
        format!(
            "Failed to start local agy --hub (is agy >= 1.6.0 on PATH?): {}",
            e
        )
    })?;

    let pid = child.id();
    let deadline = Instant::now() + Duration::from_secs(12);
    let mut found_url: Option<String> = None;

    while Instant::now() < deadline {
        if let Ok(txt) = std::fs::read_to_string(&log_path) {
            if let Some(url) = extract_hub_url(&txt) {
                if is_tcp_port_open(port) {
                    found_url = Some(url);
                    break;
                }
            }
            if let Ok(Some(status)) = child.try_wait() {
                let snippet: String = txt
                    .lines()
                    .rev()
                    .take(4)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join(" ");
                return Err(if snippet.trim().is_empty() {
                    format!("Local agy --hub exited with status {}", status)
                } else {
                    snippet
                });
            }
        }
        std::thread::sleep(Duration::from_millis(180));
    }

    let Some(url) = found_url else {
        kill_process_tree(&mut child);
        return Err("Timed out waiting for local agy --hub startup URL".to_string());
    };

    let mut pool = hub_pool().lock();
    if let Some(mut old) = pool.insert(
        key,
        ManagedHubForward {
            local_port: port,
            remote_port: port,
            remote_pid: Some(pid),
            url: url.clone(),
            child,
        },
    ) {
        kill_process_tree(&mut old.child);
    }

    Ok(AgyHubStatusResponse {
        running: true,
        server_id: None,
        local_port: Some(port),
        remote_port: Some(port),
        pid: Some(pid),
        url: Some(url),
        reused: false,
    })
}

pub async fn status_agy_hub_handler(
    Query(query): Query<AgyHubQuery>,
) -> Json<AgyHubStatusResponse> {
    let key = pool_key(query.server_id.as_deref());
    let mut pool = hub_pool().lock();
    if let Some(entry) = pool.get_mut(&key) {
        if entry.child.try_wait().ok().flatten().is_none() && is_tcp_port_open(entry.local_port) {
            return Json(AgyHubStatusResponse {
                running: true,
                server_id: query.server_id,
                local_port: Some(entry.local_port),
                remote_port: Some(entry.remote_port),
                pid: entry.remote_pid,
                url: Some(entry.url.clone()),
                reused: true,
            });
        }
        if let Some(mut stale) = pool.remove(&key) {
            kill_process_tree(&mut stale.child);
        }
    }

    Json(AgyHubStatusResponse {
        running: false,
        server_id: query.server_id,
        local_port: None,
        remote_port: None,
        pid: None,
        url: None,
        reused: false,
    })
}

pub async fn start_agy_hub_handler(
    State(state): State<AppState>,
    Json(payload): Json<AgyHubStartPayload>,
) -> Result<Json<AgyHubStatusResponse>, VeronError> {
    let server_id = payload
        .server_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let res = if let Some(sid) = server_id {
        let server = state
            .manager
            .get_server(&sid)
            .ok_or_else(|| VeronError::not_found("Server not found"))?;
        tokio::task::spawn_blocking(move || ensure_remote_hub_blocking(&server))
            .await
            .map_err(|e| VeronError::internal(format!("AGY Hub launch task failed: {}", e)))?
            .map_err(VeronError::bad_request)?
    } else {
        tokio::task::spawn_blocking(ensure_local_hub_blocking)
            .await
            .map_err(|e| VeronError::internal(format!("Local AGY Hub launch failed: {}", e)))?
            .map_err(VeronError::bad_request)?
    };

    Ok(Json(res))
}

pub async fn stop_agy_hub_handler(
    State(state): State<AppState>,
    Json(payload): Json<AgyHubStopPayload>,
) -> Result<Json<serde_json::Value>, VeronError> {
    let server_id = payload
        .server_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let key = pool_key(server_id.as_deref());

    let removed = { hub_pool().lock().remove(&key) };
    let local_stopped = if let Some(mut entry) = removed {
        kill_process_tree(&mut entry.child);
        true
    } else {
        false
    };

    let mut remote_stopped = false;
    if let Some(sid) = server_id {
        if let Some(server) = state.manager.get_server(&sid) {
            let res = tokio::task::spawn_blocking(move || {
                run_remote_python(&server, REMOTE_HUB_STOP_SCRIPT, None)
            })
            .await;
            if let Ok(Ok(out)) = res {
                let stdout = String::from_utf8_lossy(&out.stdout);
                if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(stdout.trim()) {
                    remote_stopped = parsed
                        .get("stopped")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                }
            }
        }
    }

    Ok(Json(serde_json::json!({
        "success": true,
        "stopped": local_stopped || remote_stopped
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_agy_theme_accepts_valid_payload() {
        let payload = serde_json::json!({
            "name": "veron",
            "base": "dark",
            "colors": {
                "accent": "#d97757",
                "userFg": "#d97757",
                "border": "#302f2b"
            }
        });
        let text = validate_agy_theme_json(&payload).expect("valid theme");
        assert!(text.contains("\"veron\""));
        assert!(text.contains("#d97757"));
    }

    #[test]
    fn validate_agy_theme_rejects_bad_hex_or_base() {
        let bad_base = serde_json::json!({
            "name": "veron",
            "base": "neon",
            "colors": { "accent": "#d97757" }
        });
        assert!(validate_agy_theme_json(&bad_base).is_err());

        let bad_hex = serde_json::json!({
            "name": "veron",
            "base": "dark",
            "colors": { "accent": "rgb(1,2,3)" }
        });
        assert!(validate_agy_theme_json(&bad_hex).is_err());

        let bad_name = serde_json::json!({
            "name": "../escape",
            "base": "dark",
            "colors": { "accent": "#d97757" }
        });
        assert!(validate_agy_theme_json(&bad_name).is_err());
    }

    #[test]
    fn extract_and_rewrite_hub_url_preserves_token() {
        let log =
            "  Open in your browser:  http://localhost:4414/#t=0b1e7507c80c5a7fa36791a630c7c8e4\n";
        let extracted = extract_hub_url(log).expect("url extracted");
        assert_eq!(
            extracted,
            "http://localhost:4414/#t=0b1e7507c80c5a7fa36791a630c7c8e4"
        );
        let rewritten = rewrite_hub_url_port(&extracted, 51234);
        assert_eq!(
            rewritten,
            "http://localhost:51234/#t=0b1e7507c80c5a7fa36791a630c7c8e4"
        );
    }
}
