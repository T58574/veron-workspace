//! Antigravity CLI (`agy 1.6.0+`) live theme sync
//! (`~/.gemini/antigravity-cli/themes/veron.json`, locally and per SSH user).

use crate::remote_exec::run_remote_python;
use crate::server::{AppState, VeronError};
use crate::session::RemoteServer;
use axum::{extract::State, Json};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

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
}
