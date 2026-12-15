use crate::fs_policy::{is_protected_path, FsScope};
use crate::remote_exec::{b64_literal, run_remote_python};
use crate::server::{AppState, VeronError};
use crate::session::{NamedConfig, RemoteServer};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path as StdPath, PathBuf};

/// Maximum config file size supported by the built-in editor (2 MiB).
pub const MAX_CONFIG_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigContentResponse {
    pub content: String,
    pub sha256: String,
    pub size: u64,
    pub exists: bool,
    pub resolved_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SaveConfigContentPayload {
    pub content: String,
    #[serde(default)]
    pub expected_sha256: Option<String>,
    #[serde(default)]
    pub create_backup: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveConfigContentResponse {
    pub sha256: String,
    pub size: u64,
    pub resolved_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestartServiceResponse {
    pub success: bool,
    pub service: String,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Validates a systemd unit name strictly so no flags or shell metacharacters can sneak in.
pub fn is_valid_service_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 128 || trimmed.starts_with('-') {
        return false;
    }
    trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'@' | b'-'))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{:02x}", byte);
    }
    hex
}

/// Resolve existing path or nearest existing ancestor via `canonicalize()` so
/// symlinks, `..`, and Windows `\\?\` prefixes cannot bypass protection checks.
fn canonicalize_for_policy(path: &StdPath) -> Result<PathBuf, VeronError> {
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(VeronError::new(
            StatusCode::FORBIDDEN,
            "Parent directory traversal ('..') is not allowed in local config paths",
        ));
    }

    if path.exists() {
        return path
            .canonicalize()
            .map_err(|e| VeronError::internal(format!("Failed to resolve path: {}", e)));
    }

    // Walk up to the nearest existing ancestor, canonicalize it, then re-append tail.
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut cur = path.to_path_buf();
    while !cur.exists() {
        let Some(name) = cur.file_name() else {
            return Err(VeronError::bad_request(
                "Cannot resolve parent directory for config path",
            ));
        };
        tail.push(name.to_os_string());
        if !cur.pop() {
            return Err(VeronError::bad_request(
                "Cannot resolve parent directory for config path",
            ));
        }
    }
    let mut resolved = cur
        .canonicalize()
        .map_err(|e| VeronError::internal(format!("Failed to resolve ancestor path: {}", e)))?;
    for part in tail.into_iter().rev() {
        resolved.push(part);
    }
    Ok(resolved)
}

fn expand_local_path(raw: &str) -> Result<PathBuf, VeronError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(VeronError::bad_request("Config path cannot be empty"));
    }

    let path = if trimmed == "~" || trimmed.starts_with("~/") || trimmed.starts_with("~\\") {
        let home = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .map_err(|_| VeronError::internal("Unable to resolve home directory"))?;
        let rest = trimmed
            .strip_prefix("~/")
            .or_else(|| trimmed.strip_prefix("~\\"))
            .unwrap_or("");
        if rest.is_empty() {
            PathBuf::from(home)
        } else {
            PathBuf::from(home).join(rest)
        }
    } else {
        PathBuf::from(trimmed)
    };

    if is_protected_path(trimmed, FsScope::Local) {
        return Err(VeronError::new(
            StatusCode::FORBIDDEN,
            "Access to protected system paths is blocked for local configs",
        ));
    }

    let resolved = canonicalize_for_policy(&path)?;
    let normalized = resolved.to_string_lossy().to_string();
    if is_protected_path(&normalized, FsScope::Local) {
        return Err(VeronError::new(
            StatusCode::FORBIDDEN,
            "Access to protected system paths is blocked for local configs",
        ));
    }

    Ok(resolved)
}

fn ensure_path_confined(path: &StdPath, allowed_roots: &[PathBuf]) -> Result<(), VeronError> {
    if allowed_roots.is_empty() || !allowed_roots.iter().any(|root| path.starts_with(root)) {
        return Err(VeronError::new(
            StatusCode::FORBIDDEN,
            "Local config path must reside inside the user's home or an allowed workspace root",
        ));
    }
    Ok(())
}

fn conflict_response(current_sha256: &str) -> Response {
    (
        StatusCode::CONFLICT,
        Json(serde_json::json!({
            "error": "File changed externally since it was loaded. Reload or force overwrite.",
            "code": "CONFLICT",
            "current_sha256": current_sha256,
        })),
    )
        .into_response()
}

pub fn read_local_config(raw_path: &str) -> Result<ConfigContentResponse, VeronError> {
    let path = expand_local_path(raw_path)?;
    let resolved_path = path.to_string_lossy().to_string();

    if !path.exists() {
        return Ok(ConfigContentResponse {
            content: String::new(),
            sha256: String::new(),
            size: 0,
            exists: false,
            resolved_path,
            mode: None,
        });
    }

    let meta = std::fs::metadata(&path)
        .map_err(|e| VeronError::internal(format!("Failed to inspect file: {}", e)))?;
    if meta.is_dir() {
        return Err(VeronError::bad_request(
            "Target path is a directory, not a file",
        ));
    }
    if meta.len() > MAX_CONFIG_BYTES as u64 {
        return Err(VeronError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!(
                "File exceeds the {} MiB editor limit",
                MAX_CONFIG_BYTES / (1024 * 1024)
            ),
        ));
    }

    let bytes = std::fs::read(&path)
        .map_err(|e| VeronError::internal(format!("Failed to read file: {}", e)))?;
    let content = String::from_utf8(bytes.clone())
        .map_err(|_| VeronError::bad_request("File is not valid UTF-8 text"))?;
    let sha256 = sha256_hex(&bytes);

    #[cfg(unix)]
    let mode = {
        use std::os::unix::fs::PermissionsExt;
        Some(format!("{:04o}", meta.permissions().mode() & 0o7777))
    };
    #[cfg(not(unix))]
    let mode: Option<String> = None;

    Ok(ConfigContentResponse {
        content,
        sha256,
        size: bytes.len() as u64,
        exists: true,
        resolved_path,
        mode,
    })
}

pub enum LocalWriteError {
    Conflict { current_sha256: String },
    Error(VeronError),
}

pub fn write_local_config(
    raw_path: &str,
    content: &str,
    expected_sha256: Option<&str>,
    is_secret: bool,
    create_backup: bool,
) -> Result<SaveConfigContentResponse, LocalWriteError> {
    let bytes = content.as_bytes();
    if bytes.len() > MAX_CONFIG_BYTES {
        return Err(LocalWriteError::Error(VeronError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!(
                "Content exceeds the {} MiB editor limit",
                MAX_CONFIG_BYTES / (1024 * 1024)
            ),
        )));
    }

    let path = expand_local_path(raw_path).map_err(LocalWriteError::Error)?;
    let resolved_path = path.to_string_lossy().to_string();

    #[cfg(unix)]
    let mut existing_mode: Option<u32> = None;

    let mut existing_bytes: Option<Vec<u8>> = None;
    if path.exists() {
        let meta = std::fs::metadata(&path).map_err(|e| {
            LocalWriteError::Error(VeronError::internal(format!(
                "Failed to inspect file: {}",
                e
            )))
        })?;
        if meta.is_dir() {
            return Err(LocalWriteError::Error(VeronError::bad_request(
                "Target path is a directory, not a file",
            )));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            existing_mode = Some(meta.permissions().mode() & 0o7777);
        }
        let current = std::fs::read(&path).map_err(|e| {
            LocalWriteError::Error(VeronError::internal(format!(
                "Failed to read existing file: {}",
                e
            )))
        })?;
        let current_sha = sha256_hex(&current);
        if let Some(exp) = expected_sha256 {
            let exp_trimmed = exp.trim();
            if !exp_trimmed.is_empty() && exp_trimmed != current_sha {
                return Err(LocalWriteError::Conflict {
                    current_sha256: current_sha,
                });
            }
        }
        existing_bytes = Some(current);
    }

    let parent = path.parent().unwrap_or_else(|| StdPath::new("."));
    if !parent.as_os_str().is_empty() {
        std::fs::create_dir_all(parent).map_err(|e| {
            LocalWriteError::Error(VeronError::internal(format!(
                "Failed to create parent directory: {}",
                e
            )))
        })?;
    }

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| LocalWriteError::Error(VeronError::bad_request("Invalid file path")))?;

    let backup_path = if create_backup {
        if let Some(ref prev) = existing_bytes {
            let bak = parent.join(format!("{}.bak", file_name));
            write_file_with_mode(&bak, prev, is_secret, {
                #[cfg(unix)]
                {
                    existing_mode
                }
                #[cfg(not(unix))]
                {
                    None
                }
            })
            .map_err(|e| {
                LocalWriteError::Error(VeronError::internal(format!(
                    "Failed to create backup: {}",
                    e
                )))
            })?;
            Some(bak.to_string_lossy().to_string())
        } else {
            None
        }
    } else {
        None
    };

    let tmp = parent.join(format!(".{}.veron-tmp-{}", file_name, uuid::Uuid::new_v4()));
    write_file_with_mode(&tmp, bytes, is_secret, {
        #[cfg(unix)]
        {
            existing_mode
        }
        #[cfg(not(unix))]
        {
            None
        }
    })
    .map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        LocalWriteError::Error(VeronError::internal(format!(
            "Failed to write temporary file: {}",
            e
        )))
    })?;

    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        LocalWriteError::Error(VeronError::internal(format!(
            "Failed to replace config file: {}",
            e
        )))
    })?;

    Ok(SaveConfigContentResponse {
        sha256: sha256_hex(bytes),
        size: bytes.len() as u64,
        resolved_path,
        backup_path,
    })
}

fn write_file_with_mode(
    path: &StdPath,
    bytes: &[u8],
    is_secret: bool,
    existing_mode: Option<u32>,
) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let target_mode = if is_secret {
            0o600
        } else {
            existing_mode.unwrap_or(0o644)
        };
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(target_mode)
            .open(path)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(target_mode))?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = (is_secret, existing_mode);
        std::fs::write(path, bytes)
    }
}

fn read_remote_config(
    server: &RemoteServer,
    raw_path: &str,
) -> Result<ConfigContentResponse, VeronError> {
    let script = format!(
        r#"
import base64, hashlib, json, os, stat, sys
raw_path = base64.b64decode({raw_path}).decode('utf-8')
max_bytes = {max_bytes}
path = os.path.expanduser(raw_path)
if not os.path.exists(path):
    print(json.dumps({{"ok": True, "exists": False, "content": "", "sha256": "", "size": 0, "resolved_path": path, "mode": None}}))
    sys.exit(0)
if os.path.isdir(path):
    print(json.dumps({{"ok": False, "status": 400, "error": "Target path is a directory, not a file"}}))
    sys.exit(0)
st = os.stat(path)
if st.st_size > max_bytes:
    print(json.dumps({{"ok": False, "status": 413, "error": "File exceeds the 2 MiB editor limit"}}))
    sys.exit(0)
try:
    with open(path, 'rb') as f:
        data = f.read(max_bytes + 1)
    if len(data) > max_bytes:
        print(json.dumps({{"ok": False, "status": 413, "error": "File exceeds the 2 MiB editor limit"}}))
        sys.exit(0)
    text = data.decode('utf-8')
except UnicodeDecodeError:
    print(json.dumps({{"ok": False, "status": 400, "error": "File is not valid UTF-8 text"}}))
    sys.exit(0)
except Exception as e:
    print(json.dumps({{"ok": False, "status": 500, "error": str(e)}}))
    sys.exit(0)
digest = hashlib.sha256(data).hexdigest()
mode = format(stat.S_IMODE(st.st_mode), '04o')
print(json.dumps({{"ok": True, "exists": True, "content": text, "sha256": digest, "size": len(data), "resolved_path": path, "mode": mode}}))
"#,
        raw_path = b64_literal(raw_path),
        max_bytes = MAX_CONFIG_BYTES,
    );

    let output = run_remote_python(server, &script, None)
        .map_err(|e| VeronError::bad_gateway(format!("SSH error: {}", e)))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(VeronError::bad_gateway(if stderr.is_empty() {
            "Remote SSH command failed".to_string()
        } else {
            format!("SSH failed: {}", stderr)
        }));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim()).map_err(|e| {
        VeronError::bad_gateway(format!("Invalid response from remote host: {}", e))
    })?;

    if parsed.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        let status_code = parsed
            .get("status")
            .and_then(|v| v.as_u64())
            .and_then(|c| StatusCode::from_u16(c as u16).ok())
            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let msg = parsed
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Failed to read remote config");
        return Err(VeronError::new(status_code, msg));
    }

    Ok(ConfigContentResponse {
        content: parsed["content"].as_str().unwrap_or_default().to_string(),
        sha256: parsed["sha256"].as_str().unwrap_or_default().to_string(),
        size: parsed["size"].as_u64().unwrap_or(0),
        exists: parsed["exists"].as_bool().unwrap_or(false),
        resolved_path: parsed["resolved_path"]
            .as_str()
            .unwrap_or(raw_path)
            .to_string(),
        mode: parsed["mode"].as_str().map(|s| s.to_string()),
    })
}

fn write_remote_config(
    server: &RemoteServer,
    raw_path: &str,
    content: &str,
    expected_sha256: Option<&str>,
    is_secret: bool,
    create_backup: bool,
) -> Result<SaveConfigContentResponse, LocalWriteError> {
    if content.len() > MAX_CONFIG_BYTES {
        return Err(LocalWriteError::Error(VeronError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!(
                "Content exceeds the {} MiB editor limit",
                MAX_CONFIG_BYTES / (1024 * 1024)
            ),
        )));
    }

    let payload = serde_json::json!({
        "path": raw_path,
        "content": content,
        "expected_sha256": expected_sha256.unwrap_or(""),
        "is_secret": is_secret,
        "create_backup": create_backup,
    });
    let payload_bytes = serde_json::to_vec(&payload)
        .map_err(|e| LocalWriteError::Error(VeronError::internal(e.to_string())))?;

    let script = r#"
import hashlib, json, os, stat, sys, uuid

payload = json.loads(sys.stdin.read())
raw_path = payload['path']
content = payload['content']
expected_sha = (payload.get('expected_sha256') or '').strip()
is_secret = bool(payload.get('is_secret', False))
create_backup = bool(payload.get('create_backup', True))

path = os.path.expanduser(raw_path)
data = content.encode('utf-8')
existing_mode = None
existing_data = None

try:
    if os.path.exists(path):
        if os.path.isdir(path):
            print(json.dumps({"ok": False, "status": 400, "error": "Target path is a directory, not a file"}))
            sys.exit(0)
        st = os.stat(path)
        existing_mode = stat.S_IMODE(st.st_mode)
        with open(path, 'rb') as f:
            existing_data = f.read()
        current_sha = hashlib.sha256(existing_data).hexdigest()
        if expected_sha and expected_sha != current_sha:
            print(json.dumps({"ok": False, "status": 409, "code": "CONFLICT", "current_sha256": current_sha, "error": "File changed externally"}))
            sys.exit(0)

    parent = os.path.dirname(path) or '.'
    os.makedirs(parent, exist_ok=True)
    target_mode = 0o600 if is_secret else (existing_mode if existing_mode is not None else 0o644)

    def write_secure(dst, raw_bytes, mode):
        fd = os.open(dst, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, mode)
        try:
            with os.fdopen(fd, 'wb') as f:
                f.write(raw_bytes)
                f.flush()
                os.fsync(f.fileno())
        except Exception:
            try:
                os.close(fd)
            except Exception:
                pass
            raise
        os.chmod(dst, mode)

    backup_path = None
    if create_backup and existing_data is not None:
        backup_path = path + '.bak'
        write_secure(backup_path, existing_data, target_mode)

    tmp_path = os.path.join(parent, f".{os.path.basename(path)}.veron-tmp-{uuid.uuid4().hex}")
    try:
        write_secure(tmp_path, data, target_mode)
        os.replace(tmp_path, path)
    except Exception:
        try:
            if os.path.exists(tmp_path):
                os.unlink(tmp_path)
        except Exception:
            pass
        raise

    new_sha = hashlib.sha256(data).hexdigest()
    print(json.dumps({"ok": True, "sha256": new_sha, "size": len(data), "resolved_path": path, "backup_path": backup_path}))
except Exception as e:
    print(json.dumps({"ok": False, "status": 500, "error": str(e)}))
"#;

    let output = run_remote_python(server, script, Some(&payload_bytes)).map_err(|e| {
        LocalWriteError::Error(VeronError::bad_gateway(format!("SSH error: {}", e)))
    })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(LocalWriteError::Error(VeronError::bad_gateway(
            if stderr.is_empty() {
                "Remote SSH write command failed".to_string()
            } else {
                format!("SSH failed: {}", stderr)
            },
        )));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim()).map_err(|e| {
        LocalWriteError::Error(VeronError::bad_gateway(format!(
            "Invalid response from remote host: {}",
            e
        )))
    })?;

    if parsed.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        if parsed.get("code").and_then(|v| v.as_str()) == Some("CONFLICT") {
            let current_sha256 = parsed
                .get("current_sha256")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            return Err(LocalWriteError::Conflict { current_sha256 });
        }
        let status_code = parsed
            .get("status")
            .and_then(|v| v.as_u64())
            .and_then(|c| StatusCode::from_u16(c as u16).ok())
            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let msg = parsed
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Failed to write remote config");
        return Err(LocalWriteError::Error(VeronError::new(status_code, msg)));
    }

    Ok(SaveConfigContentResponse {
        sha256: parsed["sha256"].as_str().unwrap_or_default().to_string(),
        size: parsed["size"].as_u64().unwrap_or(0),
        resolved_path: parsed["resolved_path"]
            .as_str()
            .unwrap_or(raw_path)
            .to_string(),
        backup_path: parsed["backup_path"].as_str().map(|s| s.to_string()),
    })
}

fn restart_remote_service(
    server: &RemoteServer,
    service: &str,
    user_unit: bool,
) -> Result<RestartServiceResponse, VeronError> {
    let script = format!(
        r#"
import base64, json, subprocess
svc = base64.b64decode({svc}).decode('utf-8')
user_unit = {user_unit}
cmd = ['systemctl', '--user', 'restart', svc] if user_unit else ['systemctl', 'restart', svc]
res = subprocess.run(cmd, capture_output=True, text=True, timeout=25)
print(json.dumps({{
    "success": res.returncode == 0,
    "service": svc,
    "exit_code": res.returncode,
    "stdout": res.stdout or "",
    "stderr": res.stderr or "",
}}))
"#,
        svc = b64_literal(service),
        user_unit = if user_unit { "True" } else { "False" },
    );

    let output = run_remote_python(server, &script, None)
        .map_err(|e| VeronError::bad_gateway(format!("SSH error: {}", e)))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(VeronError::bad_gateway(if stderr.is_empty() {
            "Remote SSH restart failed".to_string()
        } else {
            format!("SSH failed: {}", stderr)
        }));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str::<RestartServiceResponse>(stdout.trim()).map_err(|e| {
        VeronError::bad_gateway(format!("Invalid restart response from remote host: {}", e))
    })
}

pub async fn get_configs_handler(State(state): State<AppState>) -> impl IntoResponse {
    Json(state.manager.get_configs()).into_response()
}

pub async fn save_config_handler(
    State(state): State<AppState>,
    Json(config): Json<NamedConfig>,
) -> Result<Json<NamedConfig>, VeronError> {
    if config.name.trim().is_empty() {
        return Err(VeronError::bad_request("Config name is required"));
    }
    if config.path.trim().is_empty() || config.path.contains('\0') {
        return Err(VeronError::bad_request("Config path is required"));
    }
    if let Some(ref svc) = config.restart_service {
        if !svc.trim().is_empty() && !is_valid_service_name(svc) {
            return Err(VeronError::bad_request(
                "Invalid systemd service name (allowed: letters, digits, _, ., @, -)",
            ));
        }
    }
    if let Some(ref srv_id) = config.server_id {
        if !srv_id.trim().is_empty() && state.manager.get_server(srv_id.trim()).is_none() {
            return Err(VeronError::not_found("Selected server not found"));
        }
    }

    let saved = state.manager.save_config(config);
    Ok(Json(saved))
}

pub async fn delete_config_handler(
    Path(id): Path<String>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let success = state.manager.delete_config(&id);
    Json(serde_json::json!({ "success": success })).into_response()
}

pub async fn get_config_content_handler(
    Path(id): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<ConfigContentResponse>, VeronError> {
    let config = state
        .manager
        .get_config(&id)
        .ok_or_else(|| VeronError::not_found("Config not found"))?;

    let result = if let Some(ref srv_id) = config.server_id {
        let server = state
            .manager
            .get_server(srv_id)
            .ok_or_else(|| VeronError::not_found("Linked server not found"))?;
        let path = config.path.clone();
        tokio::task::spawn_blocking(move || read_remote_config(&server, &path))
            .await
            .map_err(|e| VeronError::internal(e.to_string()))??
    } else {
        let path = config.path.clone();
        let allowed_roots =
            crate::server::handlers::files::confinement::local_fs_allowed_roots(&state.manager);
        tokio::task::spawn_blocking(move || {
            let resolved = expand_local_path(&path)?;
            ensure_path_confined(&resolved, &allowed_roots)?;
            read_local_config(&resolved.to_string_lossy())
        })
        .await
        .map_err(|e| VeronError::internal(e.to_string()))??
    };

    Ok(Json(result))
}

pub async fn save_config_content_handler(
    Path(id): Path<String>,
    State(state): State<AppState>,
    Json(payload): Json<SaveConfigContentPayload>,
) -> Response {
    let Some(config) = state.manager.get_config(&id) else {
        return VeronError::not_found("Config not found").into_response();
    };

    let create_backup = payload.create_backup.unwrap_or(true);
    let expected = payload.expected_sha256;
    let content = payload.content;
    let is_secret = config.is_secret;
    let path = config.path.clone();

    let result = if let Some(ref srv_id) = config.server_id {
        let Some(server) = state.manager.get_server(srv_id) else {
            return VeronError::not_found("Linked server not found").into_response();
        };
        match tokio::task::spawn_blocking(move || {
            write_remote_config(
                &server,
                &path,
                &content,
                expected.as_deref(),
                is_secret,
                create_backup,
            )
        })
        .await
        {
            Ok(r) => r,
            Err(e) => return VeronError::internal(e.to_string()).into_response(),
        }
    } else {
        let allowed_roots =
            crate::server::handlers::files::confinement::local_fs_allowed_roots(&state.manager);
        match tokio::task::spawn_blocking(move || {
            let resolved = expand_local_path(&path).map_err(LocalWriteError::Error)?;
            ensure_path_confined(&resolved, &allowed_roots).map_err(LocalWriteError::Error)?;
            write_local_config(
                &resolved.to_string_lossy(),
                &content,
                expected.as_deref(),
                is_secret,
                create_backup,
            )
        })
        .await
        {
            Ok(r) => r,
            Err(e) => return VeronError::internal(e.to_string()).into_response(),
        }
    };

    match result {
        Ok(saved) => Json(saved).into_response(),
        Err(LocalWriteError::Conflict { current_sha256 }) => conflict_response(&current_sha256),
        Err(LocalWriteError::Error(err)) => err.into_response(),
    }
}

pub async fn restart_config_service_handler(
    Path(id): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<RestartServiceResponse>, VeronError> {
    let config = state
        .manager
        .get_config(&id)
        .ok_or_else(|| VeronError::not_found("Config not found"))?;

    let service = config
        .restart_service
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| VeronError::bad_request("No systemd service configured for this config"))?
        .to_string();

    if !is_valid_service_name(&service) {
        return Err(VeronError::bad_request("Invalid systemd service name"));
    }

    let user_unit = config.restart_user_unit;

    if let Some(ref srv_id) = config.server_id {
        let server = state
            .manager
            .get_server(srv_id)
            .ok_or_else(|| VeronError::not_found("Linked server not found"))?;
        let res = tokio::task::spawn_blocking(move || {
            restart_remote_service(&server, &service, user_unit)
        })
        .await
        .map_err(|e| VeronError::internal(e.to_string()))??;
        Ok(Json(res))
    } else {
        #[cfg(target_os = "linux")]
        {
            let res = tokio::task::spawn_blocking(move || {
                let mut cmd = std::process::Command::new("systemctl");
                if user_unit {
                    cmd.arg("--user");
                }
                cmd.args(["restart", &service]);
                let out = cmd
                    .output()
                    .map_err(|e| VeronError::internal(format!("Failed to run systemctl: {}", e)))?;
                Ok::<RestartServiceResponse, VeronError>(RestartServiceResponse {
                    success: out.status.success(),
                    service,
                    exit_code: out.status.code().unwrap_or(-1),
                    stdout: String::from_utf8_lossy(&out.stdout).to_string(),
                    stderr: String::from_utf8_lossy(&out.stderr).to_string(),
                })
            })
            .await
            .map_err(|e| VeronError::internal(e.to_string()))??;
            Ok(Json(res))
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = user_unit;
            Err(VeronError::bad_request(
                "Systemd service restart is only supported on Linux / SSH servers",
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::{create_router, AppState};
    use crate::session::{paths::VeronPaths, SessionManager};
    use axum::body::Body;
    use axum::http::Request;
    use std::sync::Arc;
    use tower::ServiceExt;

    fn temp_dir(label: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("veron_cfg_{}_{}", label, uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn service_name_validation_blocks_injection() {
        assert!(is_valid_service_name("my-service.service"));
        assert!(is_valid_service_name("veron_bridge@1.service"));
        assert!(is_valid_service_name("nginx"));
        assert!(!is_valid_service_name(""));
        assert!(!is_valid_service_name("   "));
        assert!(!is_valid_service_name("--user"));
        assert!(!is_valid_service_name("my-service; rm -rf /"));
        assert!(!is_valid_service_name("alt bridge"));
        assert!(!is_valid_service_name("../evil"));
    }

    #[test]
    fn local_config_write_conflict_backup_and_secret_mode() {
        let dir = temp_dir("local");
        let file = dir.join("nested").join("secrets.env");
        let file_str = file.to_string_lossy().to_string();

        // Reading missing file succeeds with exists = false
        let initial = read_local_config(&file_str).expect("read missing");
        assert!(!initial.exists);
        assert_eq!(initial.content, "");

        // First write creates parent dirs and sets 0600 on Unix
        let saved1 = write_local_config(&file_str, "TOKEN=alpha\n", None, true, true)
            .ok()
            .expect("first write");
        assert!(file.exists());
        assert!(saved1.backup_path.is_none());

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o7777;
            assert_eq!(mode, 0o600, "secret config must be 0600");
        }

        // Wrong expected_sha256 triggers conflict without modifying the file
        match write_local_config(&file_str, "TOKEN=beta\n", Some("deadbeef"), true, true) {
            Err(LocalWriteError::Conflict { current_sha256 }) => {
                assert_eq!(current_sha256, saved1.sha256);
            }
            _ => panic!("expected conflict error"),
        }
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "TOKEN=alpha\n");

        // Matching expected_sha256 writes atomically and creates .bak with 0600
        let saved2 =
            write_local_config(&file_str, "TOKEN=beta\n", Some(&saved1.sha256), true, true)
                .ok()
                .expect("second write");
        assert_ne!(saved2.sha256, saved1.sha256);
        let bak = PathBuf::from(saved2.backup_path.expect("backup path"));
        assert_eq!(std::fs::read_to_string(&bak).unwrap(), "TOKEN=alpha\n");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "TOKEN=beta\n");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let bak_mode = std::fs::metadata(&bak).unwrap().permissions().mode() & 0o7777;
            assert_eq!(bak_mode, 0o600, "secret backup must also be 0600");
        }

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn local_config_blocks_protected_system_paths() {
        let err = read_local_config("/etc/passwd").unwrap_err();
        assert_eq!(err.status, StatusCode::FORBIDDEN);
    }

    fn loopback_request(method: &str, uri: &str, body: Option<String>) -> Request<Body> {
        let mut builder =
            Request::builder()
                .method(method)
                .uri(uri)
                .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
                    [127, 0, 0, 1],
                    12345,
                ))));
        if body.is_some() {
            builder = builder.header("content-type", "application/json");
        }
        builder
            .body(match body {
                Some(b) => Body::from(b),
                None => Body::empty(),
            })
            .unwrap()
    }

    #[tokio::test]
    async fn configs_http_api_round_trip_and_conflict() {
        let root = temp_dir("http");
        let target_file = root.join("altconfig.md");
        let manager = Arc::new(SessionManager::with_paths(VeronPaths::in_dir(
            root.join(".veron"),
        )));
        manager.add_workspace(
            "cfg-test".to_string(),
            Some(root.to_string_lossy().into_owned()),
            None,
            None,
            None,
        );
        let app = create_router(AppState::for_test(manager.clone()));

        // 1. Create named config
        let create_body = serde_json::json!({
            "id": "",
            "name": "altconfig",
            "server_id": null,
            "path": target_file.to_string_lossy(),
            "format": "markdown",
            "is_secret": false,
            "restart_service": null,
            "restart_user_unit": true,
            "description": "Agent prompt"
        });
        let resp = app
            .clone()
            .oneshot(loopback_request(
                "POST",
                "/api/configs",
                Some(create_body.to_string()),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 16384).await.unwrap();
        let created: NamedConfig = serde_json::from_slice(&bytes).unwrap();
        assert!(!created.id.is_empty());
        assert_eq!(created.name, "altconfig");

        // 2. Save content
        let put_body = serde_json::json!({
            "content": "# Hello Veron\n",
            "expected_sha256": null,
            "create_backup": true
        });
        let resp = app
            .clone()
            .oneshot(loopback_request(
                "PUT",
                &format!("/api/configs/{}/content", created.id),
                Some(put_body.to_string()),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // 3. Read content back
        let resp = app
            .clone()
            .oneshot(loopback_request(
                "GET",
                &format!("/api/configs/{}/content", created.id),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 16384).await.unwrap();
        let loaded: ConfigContentResponse = serde_json::from_slice(&bytes).unwrap();
        assert!(loaded.exists);
        assert_eq!(loaded.content, "# Hello Veron\n");

        // 4. Stale expected_sha256 returns 409 Conflict
        let conflict_body = serde_json::json!({
            "content": "# Stale\n",
            "expected_sha256": "0000",
            "create_backup": true
        });
        let resp = app
            .clone()
            .oneshot(loopback_request(
                "PUT",
                &format!("/api/configs/{}/content", created.id),
                Some(conflict_body.to_string()),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT);

        // 5. Delete config entry (keeps file on disk!)
        let resp = app
            .clone()
            .oneshot(loopback_request(
                "DELETE",
                &format!("/api/configs/{}", created.id),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(
            target_file.exists(),
            "deleting registry entry must not delete target file"
        );

        let _ = std::fs::remove_dir_all(root);
    }
}
