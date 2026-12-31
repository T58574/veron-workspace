//! Antigravity CLI (`agy 1.6.0+`) live theme sync
//! (`~/.gemini/antigravity-cli/themes/veron.json`, locally and per SSH user).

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
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const MAX_THEME_JSON_BYTES: usize = 32 * 1024;
const VERON_THEME_FILE: &str = "veron.json";
const VERON_THEME_NAME: &str = "veron";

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

        // Deduplicate by (host, port, user) so two profiles for the same Linux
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

const CONTEXT_TAIL_BYTES: u64 = 48 * 1024;
const CONTEXT_CACHE_TTL: Duration = Duration::from_secs(15);
const CONTEXT_FORCE_COOLDOWN: Duration = Duration::from_secs(5);
const QUOTA_CACHE_TTL: Duration = Duration::from_secs(180);
const QUOTA_FORCE_COOLDOWN: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgyUsageBucket {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    pub window: String,
    pub remaining_fraction: f64,
    #[serde(default)]
    pub reset_time: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgyUsageGroup {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub buckets: Vec<AgyUsageBucket>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgyConversationSummary {
    pub conversation_id: String,
    pub title: String,
    pub workspace: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub percent: u8,
    pub remaining_percent: u8,
    pub used_tokens: u64,
    pub max_tokens: u64,
    pub is_thinking: bool,
    pub is_active: bool,
    pub last_modified_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgyContextSnapshot {
    pub used_tokens: u64,
    pub remaining_tokens: u64,
    pub max_tokens: u64,
    pub percent: u8,
    pub remaining_percent: u8,
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub output_tokens: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub is_thinking: bool,
    pub conversation_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    pub last_modified_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgyUsageResponse {
    pub ok: bool,
    pub groups: Vec<AgyUsageGroup>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_id: Option<String>,
    pub cached: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgyTelemetryResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<AgyContextSnapshot>,
    #[serde(default)]
    pub conversations: Vec<AgyConversationSummary>,
    pub groups: Vec<AgyUsageGroup>,
    pub cached_context: bool,
    pub cached_quota: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct ContextCacheEntry {
    context: Option<AgyContextSnapshot>,
    conversations: Vec<AgyConversationSummary>,
    fetched_at: Option<Instant>,
}

#[derive(Debug, Clone, Default)]
struct QuotaCacheEntry {
    groups: Vec<AgyUsageGroup>,
    fetched_at: Option<Instant>,
}

static CONTEXT_CACHE: OnceLock<Mutex<HashMap<String, ContextCacheEntry>>> = OnceLock::new();
static QUOTA_CACHE: OnceLock<Mutex<HashMap<String, QuotaCacheEntry>>> = OnceLock::new();

fn context_cache() -> &'static Mutex<HashMap<String, ContextCacheEntry>> {
    CONTEXT_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn quota_cache() -> &'static Mutex<HashMap<String, QuotaCacheEntry>> {
    QUOTA_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn is_cache_fresh(
    fetched_at: Option<Instant>,
    ttl: Duration,
    force: bool,
    cooldown: Duration,
) -> bool {
    let Some(ts) = fetched_at else {
        return false;
    };
    let elapsed = ts.elapsed();
    if force {
        elapsed < cooldown
    } else {
        elapsed < ttl
    }
}

pub fn infer_max_context_tokens(model: Option<&str>) -> u64 {
    let m = model.unwrap_or("").to_ascii_lowercase();
    if m.contains("claude") || m.contains("sonnet") || m.contains("opus") || m.contains("haiku") {
        200_000
    } else if m.contains("gpt-4o")
        || m.contains("gpt-4-turbo")
        || m.contains("o1")
        || m.contains("o3")
    {
        128_000
    } else {
        1_000_000
    }
}

/// Parses context usage from the tail chunk of `transcript.jsonl`.
/// Safely skips any truncated leading line produced by seeking from EOF.
pub fn parse_context_from_jsonl_tail(
    tail: &str,
    conversation_id: &str,
    last_modified_ms: u64,
) -> Option<AgyContextSnapshot> {
    let mut last_meaningful_type: Option<&'static str> = None;
    let mut last_has_content = false;
    let mut last_input: u64 = 0;
    let mut last_cache_read: u64 = 0;
    let mut last_output: u64 = 0;
    let mut last_model: Option<String> = None;
    let mut found_usage = false;

    for raw_line in tail.lines().rev() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || !trimmed.starts_with('{') {
            continue;
        }
        let Ok(entry) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            continue;
        };

        let kind = entry.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let source = entry.get("source").and_then(|v| v.as_str()).unwrap_or("");

        if last_meaningful_type.is_none() {
            if kind == "USER_INPUT" && source == "USER_EXPLICIT" {
                last_meaningful_type = Some("USER_INPUT");
                last_has_content = true;
            } else if kind == "PLANNER_RESPONSE" && source == "MODEL" {
                let content = entry
                    .get("content")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                let has_tools = entry
                    .get("tool_calls")
                    .and_then(|v| v.as_array())
                    .is_some_and(|a| !a.is_empty());
                last_meaningful_type = Some(if has_tools && content.is_empty() {
                    "TOOL_CALL"
                } else {
                    "PLANNER_RESPONSE"
                });
                last_has_content = !content.is_empty();
            }
        }

        if !found_usage {
            let inp = entry.get("input_tokens").and_then(|v| v.as_u64());
            let cache = entry.get("cache_read_tokens").and_then(|v| v.as_u64());
            if inp.is_some() || cache.is_some() {
                last_input = inp.unwrap_or(0);
                last_cache_read = cache.unwrap_or(0);
                last_output = entry
                    .get("output_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                last_model = entry
                    .get("model")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
                found_usage = true;
            }
        }

        if found_usage && last_meaningful_type.is_some() {
            break;
        }
    }

    if !found_usage {
        return None;
    }

    let used_tokens = last_input.saturating_add(last_cache_read);
    let max_tokens = infer_max_context_tokens(last_model.as_deref());
    let remaining_tokens = max_tokens.saturating_sub(used_tokens);
    let percent = ((used_tokens as f64 / max_tokens as f64) * 100.0)
        .round()
        .clamp(0.0, 100.0) as u8;
    let remaining_percent = ((remaining_tokens as f64 / max_tokens as f64) * 100.0)
        .round()
        .clamp(0.0, 100.0) as u8;
    let is_thinking = matches!(last_meaningful_type, Some("USER_INPUT" | "TOOL_CALL"))
        || (last_meaningful_type == Some("PLANNER_RESPONSE") && !last_has_content);

    Some(AgyContextSnapshot {
        used_tokens,
        remaining_tokens,
        max_tokens,
        percent,
        remaining_percent,
        input_tokens: last_input,
        cache_read_tokens: last_cache_read,
        output_tokens: last_output,
        model: last_model,
        is_thinking,
        conversation_id: conversation_id.to_string(),
        title: None,
        workspace: None,
        last_modified_ms,
    })
}

const REMOTE_AGY_TELEMETRY_SCRIPT: &str = r#"
import json, os, shutil, sqlite3, subprocess, sys
from urllib.parse import unquote

req = json.loads(sys.stdin.read() or "{}")
want_context = bool(req.get("want_context", True))
want_quota = bool(req.get("want_quota", False))
tail_bytes = int(req.get("tail_bytes", 49152))
req_conv = (req.get("conversation_id") or "").strip()
req_cwd = (req.get("cwd") or "").strip().rstrip("/\\")
req_title = (req.get("title") or "").strip().lower()

out = {
    "ok": True,
    "context_tail": None,
    "conversation_id": None,
    "title": None,
    "workspace": None,
    "last_modified_ms": 0,
    "conversations": [],
    "groups": None,
    "error": None,
}

def norm_path(p):
    if not p:
        return ""
    s = p.replace("\\", "/").strip()
    if s.startswith("file://"):
        s = unquote(s[7:])
    if len(s) >= 3 and s[0] == "/" and s[2] == ":":
        s = s[1:]
    return s.rstrip("/")

def parse_workspace(raw_uris):
    if not raw_uris:
        return ""
    try:
        arr = json.loads(raw_uris) if isinstance(raw_uris, str) else raw_uris
        if isinstance(arr, list) and arr:
            return norm_path(str(arr[0]))
    except Exception:
        pass
    return norm_path(str(raw_uris))

def find_transcript(brain_dir, conv_id):
    logs_dir = os.path.join(brain_dir, conv_id, ".system_generated", "logs")
    for fname in ("transcript.jsonl", "transcript_full.jsonl"):
        p = os.path.join(logs_dir, fname)
        if os.path.isfile(p):
            try:
                st = os.stat(p)
                return p, st.st_mtime, st.st_size
            except OSError:
                pass
    return None, 0.0, 0

def is_subagent_transcript(tr_path):
    try:
        with open(tr_path, "rb") as f:
            head = f.read(2048).decode("utf-8", errors="ignore")
        first = head.splitlines()[0] if head else ""
        if '"type":"SYSTEM_MESSAGE"' in first or '"type": "SYSTEM_MESSAGE"' in first:
            if "sender=" in first:
                return True
    except OSError:
        pass
    return False

def read_tail(tr_path, size):
    try:
        with open(tr_path, "rb") as f:
            if size > tail_bytes:
                f.seek(size - tail_bytes)
            return f.read().decode("utf-8", errors="ignore")
    except OSError:
        return None

if want_context:
    cli_dir = os.path.expanduser("~/.gemini/antigravity-cli")
    brain = os.path.join(cli_dir, "brain")
    presence_dir = os.path.join(cli_dir, "presence")
    db_path = os.path.join(cli_dir, "conversation_summaries.db")
    norm_cwd = norm_path(req_cwd)
    if norm_cwd == "~":
        norm_cwd = norm_path(os.path.expanduser("~"))
    cwd_base = os.path.basename(norm_cwd) if norm_cwd else ""

    candidates = []  # dicts: conv_id, title, workspace, is_active, mtime, size, tr_path

    # Primary source: exact top-level conversations from SQLite metadata store
    if os.path.isfile(db_path) and os.path.isdir(brain):
        try:
            con = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True, timeout=1.0)
            rows = con.execute(
                "SELECT conversation_id, title, workspace_uris, not_fully_idle "
                "FROM conversation_summaries "
                "WHERE non_top_level = 0 AND (parent_conversation_id = '' OR parent_conversation_id IS NULL) "
                "ORDER BY last_modified_time DESC LIMIT 20"
            ).fetchall()
            con.close()
            for conv_id, title, ws_uris, not_idle in rows:
                if not conv_id or conv_id.startswith("."):
                    continue
                tr_path, mtime, size = find_transcript(brain, conv_id)
                if not tr_path:
                    continue
                lock_exists = os.path.exists(os.path.join(presence_dir, f"{conv_id}.lock"))
                candidates.append({
                    "conv_id": conv_id,
                    "title": (title or "").strip(),
                    "workspace": parse_workspace(ws_uris),
                    "is_active": bool(not_idle) or lock_exists,
                    "mtime": mtime,
                    "size": size,
                    "tr_path": tr_path,
                })
        except Exception:
            pass

    # Fallback when SQLite DB is absent or unreadable
    if not candidates and os.path.isdir(brain):
        try:
            entries = []
            for name in os.listdir(brain):
                if name.startswith("."):
                    continue
                p = os.path.join(brain, name)
                if os.path.isdir(p):
                    try:
                        entries.append((os.path.getmtime(p), name))
                    except OSError:
                        pass
            entries.sort(reverse=True)
            for _, name in entries[:25]:
                tr_path, mtime, size = find_transcript(brain, name)
                if not tr_path or is_subagent_transcript(tr_path):
                    continue
                lock_exists = os.path.exists(os.path.join(presence_dir, f"{name}.lock"))
                candidates.append({
                    "conv_id": name,
                    "title": "",
                    "workspace": "",
                    "is_active": lock_exists,
                    "mtime": mtime,
                    "size": size,
                    "tr_path": tr_path,
                })
                if len(candidates) >= 10:
                    break
        except OSError:
            pass

    # Build top-5 summary tails for UI session switcher
    for c in candidates[:5]:
        tail = read_tail(c["tr_path"], c["size"])
        if tail:
            out["conversations"].append({
                "conversation_id": c["conv_id"],
                "title": c["title"],
                "workspace": c["workspace"],
                "is_active": c["is_active"],
                "last_modified_ms": int(c["mtime"] * 1000),
                "context_tail": tail,
            })

    best = None
    # 1. Explicit conversation_id override
    if req_conv and not req_conv.startswith(".") and "/" not in req_conv and "\\" not in req_conv:
        for c in candidates:
            if c["conv_id"] == req_conv:
                best = c
                break
        if best is None and os.path.isdir(brain):
            tr_path, mtime, size = find_transcript(brain, req_conv)
            if tr_path:
                best = {
                    "conv_id": req_conv,
                    "title": "",
                    "workspace": "",
                    "is_active": False,
                    "mtime": mtime,
                    "size": size,
                    "tr_path": tr_path,
                }

    # 2. Match by normalized workspace path (exact -> prefix -> basename)
    def score_match(c):
        title_hit = 1 if (req_title and c["title"] and (req_title in c["title"].lower() or c["title"].lower() in req_title)) else 0
        return (title_hit, 1 if c["is_active"] else 0, c["mtime"])

    if best is None and norm_cwd and candidates:
        exact = [c for c in candidates if c["workspace"] and c["workspace"] == norm_cwd]
        if exact:
            exact.sort(key=score_match, reverse=True)
            best = exact[0]
        if best is None:
            pref = [
                c for c in candidates
                if c["workspace"] and (norm_cwd.startswith(c["workspace"] + "/") or c["workspace"].startswith(norm_cwd + "/"))
            ]
            if pref:
                pref.sort(key=score_match, reverse=True)
                best = pref[0]
        if best is None and len(cwd_base) >= 4:
            base_matches = [
                c for c in candidates
                if c["workspace"] and (os.path.basename(c["workspace"]) == cwd_base)
            ]
            if base_matches:
                base_matches.sort(key=score_match, reverse=True)
                best = base_matches[0]

    # 3. Title hint match across all candidates
    if best is None and req_title and candidates:
        title_matches = [
            c for c in candidates
            if c["title"] and (req_title in c["title"].lower() or c["title"].lower() in req_title)
        ]
        if title_matches:
            title_matches.sort(key=lambda c: (1 if c["is_active"] else 0, c["mtime"]), reverse=True)
            best = title_matches[0]

    # 4. Fallback to newest top-level conversation
    if best is None and candidates:
        best = candidates[0]

    if best is not None:
        tail = read_tail(best["tr_path"], best["size"])
        if tail:
            out["context_tail"] = tail
            out["conversation_id"] = best["conv_id"]
            out["title"] = best["title"] or None
            out["workspace"] = best["workspace"] or None
            out["last_modified_ms"] = int(best["mtime"] * 1000)

if want_quota:
    agy = shutil.which("agy")
    if not agy:
        cand = os.path.expanduser("~/.local/bin/agy")
        if os.path.isfile(cand) and os.access(cand, os.X_OK):
            agy = cand
    if not agy:
        out["error"] = "agy binary not found"
    else:
        try:
            proc = subprocess.run([agy, "usage", "--json"], capture_output=True, text=True, timeout=15)
            if proc.returncode == 0:
                data = json.loads(proc.stdout)
                out["groups"] = data.get("command", {}).get("data", {}).get("groups", [])
            else:
                out["error"] = (proc.stderr or proc.stdout or f"exit {proc.returncode}").strip()[:300]
        except Exception as e:
            out["error"] = str(e)[:300]

print(json.dumps(out))
"#;

struct RawTelemetryFetch {
    context: Option<AgyContextSnapshot>,
    conversations: Vec<AgyConversationSummary>,
    groups: Option<Vec<AgyUsageGroup>>,
    error: Option<String>,
}

fn transcript_matches_cwd(tr_path: &Path, cwd_hint: &str) -> bool {
    let trimmed = cwd_hint.trim().trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return false;
    }
    let Ok(mut f) = std::fs::File::open(tr_path) else {
        return false;
    };
    let mut head_buf = vec![0u8; 16 * 1024];
    let n = f.read(&mut head_buf).unwrap_or(0);
    if n == 0 {
        return false;
    }
    let head = String::from_utf8_lossy(&head_buf[..n]);
    if head.contains(trimmed) {
        return true;
    }
    if let Some(base) = Path::new(trimmed).file_name().and_then(|s| s.to_str()) {
        if base.len() >= 4
            && (head.contains(&format!("/{}", base)) || head.contains(&format!("\\{}", base)))
        {
            return true;
        }
    }
    false
}

fn is_subagent_transcript_file(tr_path: &Path) -> bool {
    let Ok(mut f) = std::fs::File::open(tr_path) else {
        return false;
    };
    let mut head_buf = vec![0u8; 2048];
    let n = f.read(&mut head_buf).unwrap_or(0);
    if n == 0 {
        return false;
    }
    let head = String::from_utf8_lossy(&head_buf[..n]);
    let first = head.lines().next().unwrap_or("");
    (first.contains("\"type\":\"SYSTEM_MESSAGE\"")
        || first.contains("\"type\": \"SYSTEM_MESSAGE\""))
        && first.contains("sender=")
}

fn find_local_transcript(brain: &Path, conv_id: &str) -> Option<(std::time::SystemTime, PathBuf)> {
    let logs = brain.join(conv_id).join(".system_generated").join("logs");
    for fname in ["transcript.jsonl", "transcript_full.jsonl"] {
        let tr = logs.join(fname);
        if let Ok(meta) = std::fs::metadata(&tr) {
            if meta.is_file() {
                if let Ok(mtime) = meta.modified() {
                    return Some((mtime, tr));
                }
            }
        }
    }
    None
}

fn fetch_local_context(
    cwd_hint: Option<&str>,
    conversation_id: Option<&str>,
) -> Option<AgyContextSnapshot> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)?;
    let brain = home.join(".gemini").join("antigravity-cli").join("brain");

    let mut chosen: Option<(std::time::SystemTime, String, PathBuf)> = None;

    if let Some(cid) = conversation_id
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('.') && !s.contains(['/', '\\']))
    {
        if let Some((mtime, tr)) = find_local_transcript(&brain, cid) {
            chosen = Some((mtime, cid.to_string(), tr));
        }
    }

    if chosen.is_none() {
        let entries = std::fs::read_dir(&brain).ok()?;
        let mut candidates: Vec<(std::time::SystemTime, String, PathBuf)> = Vec::new();
        for ent in entries.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            if let Some((mtime, tr)) = find_local_transcript(&brain, &name) {
                if !is_subagent_transcript_file(&tr) {
                    candidates.push((mtime, name, tr));
                }
            }
        }
        candidates.sort_by_key(|a| std::cmp::Reverse(a.0));
        candidates.truncate(15);

        if let Some(cwd) = cwd_hint.map(str::trim).filter(|s| !s.is_empty()) {
            chosen = candidates
                .iter()
                .find(|(_, _, p)| transcript_matches_cwd(p, cwd))
                .cloned();
        }
        if chosen.is_none() {
            chosen = candidates.into_iter().next();
        }
    }

    let (mtime, conv_id, tr_path) = chosen?;
    let mut file = std::fs::File::open(&tr_path).ok()?;
    let size = file.metadata().ok()?.len();
    if size > CONTEXT_TAIL_BYTES {
        let _ = file.seek(SeekFrom::Start(size - CONTEXT_TAIL_BYTES));
    }
    let mut buf = Vec::new();
    let _ = file.read_to_end(&mut buf);
    let tail = String::from_utf8_lossy(&buf);
    let mtime_ms = mtime
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    parse_context_from_jsonl_tail(&tail, &conv_id, mtime_ms)
}

fn fetch_local_quota() -> Result<Vec<AgyUsageGroup>, String> {
    let agy_cmd = which::which("agy").ok().or_else(|| {
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(|h| PathBuf::from(h).join(".local").join("bin").join("agy"))
            .filter(|p| p.is_file())
    });
    let Some(bin) = agy_cmd else {
        return Err("agy binary not found locally".to_string());
    };
    let output = std::process::Command::new(bin)
        .args(["usage", "--json"])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if err.is_empty() {
            format!("agy exited with {}", output.status)
        } else {
            err
        });
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let val: serde_json::Value =
        serde_json::from_str(&stdout).map_err(|e| format!("Invalid usage JSON: {}", e))?;
    Ok(val
        .pointer("/command/data/groups")
        .and_then(|v| serde_json::from_value::<Vec<AgyUsageGroup>>(v.clone()).ok())
        .unwrap_or_default())
}

fn fetch_remote_telemetry(
    server: &RemoteServer,
    want_context: bool,
    want_quota: bool,
    cwd_hint: Option<&str>,
    conversation_id: Option<&str>,
    title_hint: Option<&str>,
) -> RawTelemetryFetch {
    let payload = serde_json::json!({
        "want_context": want_context,
        "want_quota": want_quota,
        "tail_bytes": CONTEXT_TAIL_BYTES,
        "cwd": cwd_hint,
        "conversation_id": conversation_id,
        "title": title_hint,
    })
    .to_string();

    match run_remote_python(
        server,
        REMOTE_AGY_TELEMETRY_SCRIPT,
        Some(payload.as_bytes()),
    ) {
        Ok(output) if output.status.success() => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            match serde_json::from_str::<serde_json::Value>(stdout.trim()) {
                Ok(val) => {
                    let context =
                        val.get("context_tail")
                            .and_then(|v| v.as_str())
                            .and_then(|tail| {
                                let conv_id = val
                                    .get("conversation_id")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("");
                                let mtime = val
                                    .get("last_modified_ms")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(0);
                                let mut snap = parse_context_from_jsonl_tail(tail, conv_id, mtime)?;
                                snap.title = val
                                    .get("title")
                                    .and_then(|v| v.as_str())
                                    .map(str::to_string);
                                snap.workspace = val
                                    .get("workspace")
                                    .and_then(|v| v.as_str())
                                    .map(str::to_string);
                                Some(snap)
                            });
                    let mut conversations = Vec::new();
                    if let Some(items) = val.get("conversations").and_then(|v| v.as_array()) {
                        for item in items {
                            let conv_id = item
                                .get("conversation_id")
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            let Some(tail) = item.get("context_tail").and_then(|v| v.as_str())
                            else {
                                continue;
                            };
                            let mtime = item
                                .get("last_modified_ms")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0);
                            if let Some(snap) = parse_context_from_jsonl_tail(tail, conv_id, mtime)
                            {
                                conversations.push(AgyConversationSummary {
                                    conversation_id: conv_id.to_string(),
                                    title: item
                                        .get("title")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("")
                                        .to_string(),
                                    workspace: item
                                        .get("workspace")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("")
                                        .to_string(),
                                    model: snap.model,
                                    percent: snap.percent,
                                    remaining_percent: snap.remaining_percent,
                                    used_tokens: snap.used_tokens,
                                    max_tokens: snap.max_tokens,
                                    is_thinking: snap.is_thinking,
                                    is_active: item
                                        .get("is_active")
                                        .and_then(|v| v.as_bool())
                                        .unwrap_or(false),
                                    last_modified_ms: mtime,
                                });
                            }
                        }
                    }
                    let groups = val.get("groups").and_then(|v| {
                        if v.is_null() {
                            None
                        } else {
                            serde_json::from_value::<Vec<AgyUsageGroup>>(v.clone()).ok()
                        }
                    });
                    let error = val
                        .get("error")
                        .and_then(|v| v.as_str())
                        .map(str::to_string);
                    RawTelemetryFetch {
                        context,
                        conversations,
                        groups,
                        error,
                    }
                }
                Err(e) => RawTelemetryFetch {
                    context: None,
                    conversations: Vec::new(),
                    groups: None,
                    error: Some(format!("Invalid telemetry JSON: {}", e)),
                },
            }
        }
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            RawTelemetryFetch {
                context: None,
                conversations: Vec::new(),
                groups: None,
                error: Some(if stderr.is_empty() {
                    format!("SSH exited with {}", output.status)
                } else {
                    stderr
                }),
            }
        }
        Err(e) => RawTelemetryFetch {
            context: None,
            conversations: Vec::new(),
            groups: None,
            error: Some(e),
        },
    }
}

fn resolve_telemetry_target(
    state: &AppState,
    requested: Option<&str>,
) -> (String, Option<RemoteServer>) {
    let trimmed = requested.map(str::trim).filter(|s| !s.is_empty());
    if let Some(id) = trimmed {
        if id.eq_ignore_ascii_case("local") {
            return ("local".to_string(), None);
        }
        if let Some(srv) = state.manager.get_server(id) {
            return (srv.id.clone(), Some(srv));
        }
    }
    if let Some(first) = state.manager.get_servers().into_iter().next() {
        return (first.id.clone(), Some(first));
    }
    ("local".to_string(), None)
}

#[allow(clippy::too_many_arguments)]
async fn load_cached_telemetry(
    state: &AppState,
    requested_server_id: Option<&str>,
    cwd_hint: Option<&str>,
    conversation_id: Option<&str>,
    title_hint: Option<&str>,
    want_context: bool,
    want_quota: bool,
    force: bool,
) -> AgyTelemetryResponse {
    let (server_key, target_server) = resolve_telemetry_target(state, requested_server_id);
    let ctx_scope = conversation_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| cwd_hint.map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or("*");
    let title_scope = title_hint.map(str::trim).unwrap_or("");
    let ctx_cache_key = format!("{}::{}::{}", server_key, ctx_scope, title_scope);

    let ctx_snapshot = context_cache()
        .lock()
        .get(&ctx_cache_key)
        .cloned()
        .unwrap_or_default();
    let quota_snapshot = quota_cache()
        .lock()
        .get(&server_key)
        .cloned()
        .unwrap_or_default();

    let need_context = want_context
        && !is_cache_fresh(
            ctx_snapshot.fetched_at,
            CONTEXT_CACHE_TTL,
            force,
            CONTEXT_FORCE_COOLDOWN,
        );
    let need_quota = want_quota
        && !is_cache_fresh(
            quota_snapshot.fetched_at,
            QUOTA_CACHE_TTL,
            force,
            QUOTA_FORCE_COOLDOWN,
        );

    if !need_context && !need_quota {
        return AgyTelemetryResponse {
            ok: true,
            server_id: Some(server_key),
            context: ctx_snapshot.context,
            conversations: ctx_snapshot.conversations,
            groups: quota_snapshot.groups,
            cached_context: true,
            cached_quota: true,
            error: None,
        };
    }

    let cwd_owned = cwd_hint.map(str::to_string);
    let conv_owned = conversation_id.map(str::to_string);
    let title_owned = title_hint.map(str::to_string);
    let fetched = tokio::task::spawn_blocking(move || match target_server {
        Some(srv) => fetch_remote_telemetry(
            &srv,
            need_context,
            need_quota,
            cwd_owned.as_deref(),
            conv_owned.as_deref(),
            title_owned.as_deref(),
        ),
        None => {
            let context = if need_context {
                fetch_local_context(cwd_owned.as_deref(), conv_owned.as_deref())
            } else {
                None
            };
            let (groups, error) = if need_quota {
                match fetch_local_quota() {
                    Ok(g) => (Some(g), None),
                    Err(e) => (None, Some(e)),
                }
            } else {
                (None, None)
            };
            RawTelemetryFetch {
                context,
                conversations: Vec::new(),
                groups,
                error,
            }
        }
    })
    .await
    .unwrap_or_else(|e| RawTelemetryFetch {
        context: None,
        conversations: Vec::new(),
        groups: None,
        error: Some(format!("Telemetry task failed: {}", e)),
    });

    let now = Instant::now();
    let (final_context, final_conversations) = {
        let mut cache = context_cache().lock();
        let entry = cache.entry(ctx_cache_key).or_default();
        if need_context {
            entry.fetched_at = Some(now);
            if fetched.context.is_some() {
                entry.context = fetched.context;
            }
            if !fetched.conversations.is_empty() {
                entry.conversations = fetched.conversations;
            }
        }
        (entry.context.clone(), entry.conversations.clone())
    };
    let final_groups = {
        let mut cache = quota_cache().lock();
        let entry = cache.entry(server_key.clone()).or_default();
        if need_quota {
            entry.fetched_at = Some(now);
            if let Some(groups) = fetched.groups {
                entry.groups = groups;
            }
        }
        entry.groups.clone()
    };

    AgyTelemetryResponse {
        ok: fetched.error.is_none() || final_context.is_some() || !final_groups.is_empty(),
        server_id: Some(server_key),
        context: final_context,
        conversations: final_conversations,
        groups: final_groups,
        cached_context: !need_context,
        cached_quota: !need_quota,
        error: fetched.error,
    }
}

/// GET /api/agy/telemetry?server_id=...&cwd=...&conversation_id=...&title=...&include_quota=true|false&force=false
/// Combined, server-cached AGY context (per-pane) + 5h/weekly quota (per-server) telemetry.
pub async fn fetch_agy_telemetry_handler(
    Query(params): Query<HashMap<String, String>>,
    State(state): State<AppState>,
) -> Json<AgyTelemetryResponse> {
    let requested = params.get("server_id").map(String::as_str);
    let cwd = params.get("cwd").map(String::as_str);
    let conversation_id = params.get("conversation_id").map(String::as_str);
    let title = params.get("title").map(String::as_str);
    let include_quota = params
        .get("include_quota")
        .is_some_and(|v| matches!(v.as_str(), "1" | "true" | "yes"));
    let force = params
        .get("force")
        .is_some_and(|v| matches!(v.as_str(), "1" | "true" | "yes"));

    Json(
        load_cached_telemetry(
            &state,
            requested,
            cwd,
            conversation_id,
            title,
            true,
            include_quota,
            force,
        )
        .await,
    )
}

/// GET /api/agy/usage?server_id=...&force=false
/// Fetch 5h & weekly AGY quota usage (backed by the shared 180s TTL cache).
pub async fn fetch_agy_usage_handler(
    Query(params): Query<HashMap<String, String>>,
    State(state): State<AppState>,
) -> Json<AgyUsageResponse> {
    let requested = params.get("server_id").map(String::as_str);
    let force = params
        .get("force")
        .is_some_and(|v| matches!(v.as_str(), "1" | "true" | "yes"));
    let tel = load_cached_telemetry(&state, requested, None, None, None, false, true, force).await;
    Json(AgyUsageResponse {
        ok: tel.ok && !tel.groups.is_empty(),
        groups: tel.groups,
        error: tel.error,
        server_id: tel.server_id,
        cached: tel.cached_quota,
    })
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
    fn parses_context_from_truncated_jsonl_tail() {
        let tail = concat!(
            "truncated_partial_leading_line_without_brace\"}\n",
            "{\"type\":\"USER_INPUT\",\"source\":\"USER_EXPLICIT\",\"content\":\"hi\"}\n",
            "{\"type\":\"PLANNER_RESPONSE\",\"source\":\"MODEL\",\"model\":\"gemini-2.5-pro\",\"input_tokens\":50000,\"cache_read_tokens\":150000,\"output_tokens\":1200,\"content\":\"Done\"}\n"
        );
        let snap = parse_context_from_jsonl_tail(tail, "conv-1", 123456).expect("parsed");
        assert_eq!(snap.used_tokens, 200_000);
        assert_eq!(snap.max_tokens, 1_000_000);
        assert_eq!(snap.remaining_tokens, 800_000);
        assert_eq!(snap.percent, 20);
        assert_eq!(snap.remaining_percent, 80);
        assert!(!snap.is_thinking);
        assert_eq!(snap.conversation_id, "conv-1");
    }

    #[test]
    fn infers_context_window_by_model_family() {
        assert_eq!(infer_max_context_tokens(Some("claude-sonnet-4")), 200_000);
        assert_eq!(infer_max_context_tokens(Some("gpt-4o")), 128_000);
        assert_eq!(infer_max_context_tokens(Some("gemini-2.5-pro")), 1_000_000);
        assert_eq!(infer_max_context_tokens(None), 1_000_000);
    }

    #[test]
    fn cache_freshness_enforces_ttl_and_force_cooldown() {
        let now = Instant::now();
        assert!(is_cache_fresh(
            Some(now),
            Duration::from_secs(60),
            false,
            Duration::from_secs(10)
        ));
        assert!(is_cache_fresh(
            Some(now),
            Duration::from_secs(60),
            true,
            Duration::from_secs(10)
        ));
        assert!(!is_cache_fresh(
            None,
            Duration::from_secs(60),
            false,
            Duration::from_secs(10)
        ));
    }
}
