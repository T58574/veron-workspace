use crate::remote_exec::run_remote_python;
use crate::server::{AppState, VeronError};
use crate::session::{NamedConfig, RemoteServer};
use axum::{
    extract::{Path, State},
    Json,
};
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::path::{Path as StdPath, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeStatusResponse {
    pub server_id: String,
    pub installed: bool,
    pub version: Option<String>,
    pub env_exists: bool,
    pub service_active: String,
    pub service_enabled: bool,
    pub local_binary_available: bool,
    pub local_binary_size: Option<u64>,
}

#[derive(Debug, Deserialize, Default)]
pub struct InstallBridgePayload {
    #[serde(default)]
    pub telegram_bot_token: Option<String>,
    #[serde(default)]
    pub allowed_user_ids: Option<String>,
    #[serde(default)]
    pub owner_chat_id: Option<String>,
    #[serde(default)]
    pub start_service: Option<bool>,
    #[serde(default)]
    pub pin_configs: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallBridgeResponse {
    pub success: bool,
    pub version: Option<String>,
    pub service_active: String,
    pub env_path: String,
    pub service_path: String,
    pub pinned_config_id: Option<String>,
    pub message: String,
}

fn is_linux_elf(path: &StdPath) -> bool {
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    use std::io::Read;
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).is_ok() && magic == *b"\x7fELF"
}

/// Locates a prebuilt Linux ELF `veron-bridge` binary on this host.
pub fn resolve_local_bridge_binary() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("VERON_BRIDGE_BIN") {
        let p = PathBuf::from(explicit.trim());
        if p.is_file() && is_linux_elf(&p) {
            return Some(p);
        }
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("veron-bridge"));
            candidates.push(dir.join("resources").join("veron-bridge"));
            candidates.push(dir.join("veron-bridge-linux-x86_64"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("veron-bridge-linux-x86_64"));
        candidates
            .push(cwd.join("veron-bridge/target/x86_64-unknown-linux-musl/release/veron-bridge"));
        candidates
            .push(cwd.join("veron-bridge/target/x86_64-unknown-linux-gnu/release/veron-bridge"));
        candidates.push(cwd.join("veron-bridge/target/release/veron-bridge"));
        candidates.push(cwd.join("../veron-bridge/target/release/veron-bridge"));
        candidates.push(cwd.join("dist/veron-bridge"));
    }

    candidates
        .into_iter()
        .find(|p| p.is_file() && is_linux_elf(p))
}

fn inspect_remote_bridge(server: &RemoteServer) -> Result<serde_json::Value, VeronError> {
    let script = r#"
import json, os, subprocess

bin_path = os.path.expanduser('~/.local/bin/veron-bridge')
env_path = os.path.expanduser('~/.config/veron-bridge/.env')
installed = os.path.isfile(bin_path) and os.access(bin_path, os.X_OK)
version = None
if installed:
    try:
        r = subprocess.run([bin_path, 'version'], capture_output=True, text=True, timeout=5)
        if r.returncode == 0:
            version = r.stdout.strip()
    except Exception:
        pass

service_active = 'unknown'
service_enabled = False
try:
    r = subprocess.run(['systemctl', '--user', 'is-active', 'veron-bridge.service'], capture_output=True, text=True, timeout=5)
    service_active = (r.stdout or r.stderr or 'unknown').strip()
except Exception:
    pass
try:
    r = subprocess.run(['systemctl', '--user', 'is-enabled', 'veron-bridge.service'], capture_output=True, text=True, timeout=5)
    service_enabled = (r.returncode == 0)
except Exception:
    pass

print(json.dumps({
    "installed": installed,
    "version": version,
    "env_exists": os.path.isfile(env_path),
    "service_active": service_active,
    "service_enabled": service_enabled,
}))
"#;

    let output = run_remote_python(server, script, None)
        .map_err(|e| VeronError::bad_gateway(format!("SSH error: {}", e)))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(VeronError::bad_gateway(if stderr.is_empty() {
            "Failed to inspect veron-bridge on remote server".to_string()
        } else {
            format!("SSH failed: {}", stderr)
        }));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str::<serde_json::Value>(stdout.trim())
        .map_err(|e| VeronError::bad_gateway(format!("Invalid bridge status response: {}", e)))
}

fn deploy_remote_bridge(
    server: &RemoteServer,
    binary_bytes: &[u8],
    payload: &InstallBridgePayload,
) -> Result<serde_json::Value, VeronError> {
    let sanitize_env = |name: &str, raw: &str| -> Result<String, VeronError> {
        let trimmed = raw.trim();
        if trimmed.contains('\n') || trimmed.contains('\r') || trimmed.contains('\0') {
            return Err(VeronError::bad_request(format!(
                "{} must not contain newline or NUL characters",
                name
            )));
        }
        Ok(trimmed.to_string())
    };

    let mut env_updates = serde_json::Map::new();
    if let Some(ref tok) = payload.telegram_bot_token {
        if !tok.trim().is_empty() {
            env_updates.insert(
                "TELEGRAM_BOT_TOKEN".to_string(),
                serde_json::Value::String(sanitize_env("TELEGRAM_BOT_TOKEN", tok)?),
            );
        }
    }
    if let Some(ref ids) = payload.allowed_user_ids {
        if !ids.trim().is_empty() {
            env_updates.insert(
                "ALLOWED_USER_IDS".to_string(),
                serde_json::Value::String(sanitize_env("ALLOWED_USER_IDS", ids)?),
            );
        }
    }
    if let Some(ref cid) = payload.owner_chat_id {
        if !cid.trim().is_empty() {
            env_updates.insert(
                "OWNER_CHAT_ID".to_string(),
                serde_json::Value::String(sanitize_env("OWNER_CHAT_ID", cid)?),
            );
        }
    }

    let stdin_json = serde_json::json!({
        "binary_b64": base64::engine::general_purpose::STANDARD.encode(binary_bytes),
        "env_updates": env_updates,
        "start_service": payload.start_service.unwrap_or(true),
    });
    let stdin_bytes = serde_json::to_vec(&stdin_json)
        .map_err(|e| VeronError::internal(format!("Failed to serialize deploy payload: {}", e)))?;

    let script = r#"
import base64, json, os, subprocess, sys, uuid

payload = json.loads(sys.stdin.read())
raw_bin = base64.b64decode(payload['binary_b64'])
env_updates = payload.get('env_updates') or {}
start_service = bool(payload.get('start_service', True))

bin_dir = os.path.expanduser('~/.local/bin')
cfg_dir = os.path.expanduser('~/.config/veron-bridge')
data_dir = os.path.expanduser('~/.local/share/veron-bridge')
unit_dir = os.path.expanduser('~/.config/systemd/user')

os.makedirs(bin_dir, exist_ok=True)
os.makedirs(cfg_dir, mode=0o700, exist_ok=True)
os.chmod(cfg_dir, 0o700)
os.makedirs(data_dir, mode=0o700, exist_ok=True)
os.makedirs(unit_dir, exist_ok=True)

bin_path = os.path.join(bin_dir, 'veron-bridge')
tmp_bin = os.path.join(bin_dir, f'.veron-bridge.tmp.{uuid.uuid4().hex}')
with open(tmp_bin, 'wb') as f:
    f.write(raw_bin)
    f.flush()
    os.fsync(f.fileno())
os.chmod(tmp_bin, 0o755)
os.replace(tmp_bin, bin_path)

env_path = os.path.join(cfg_dir, '.env')
existing_lines = []
if os.path.isfile(env_path):
    with open(env_path, 'r', encoding='utf-8') as f:
        existing_lines = f.read().splitlines()

if not existing_lines:
    existing_lines = [
        '# veron-bridge configuration (0600)',
        'TELEGRAM_BOT_TOKEN=',
        'ALLOWED_USER_IDS=',
        'OWNER_CHAT_ID=',
        'VERON_HOST=127.0.0.1',
        'VERON_PORT=4567',
        'VERON_TOKEN_FILE=~/.veron/token',
    ]

if env_updates:
    updated_keys = set()
    new_lines = []
    for line in existing_lines:
        stripped = line.strip()
        if stripped and not stripped.startswith('#') and '=' in stripped:
            k = stripped.split('=', 1)[0].strip()
            if k in env_updates:
                new_lines.append(f'{k}={env_updates[k]}')
                updated_keys.add(k)
                continue
        new_lines.append(line)
    for k, v in env_updates.items():
        if k not in updated_keys:
            new_lines.append(f'{k}={v}')
    existing_lines = new_lines

tmp_env = os.path.join(cfg_dir, f'.env.tmp.{uuid.uuid4().hex}')
fd = os.open(tmp_env, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
with os.fdopen(fd, 'w', encoding='utf-8') as f:
    f.write('\n'.join(existing_lines) + '\n')
    f.flush()
    os.fsync(f.fileno())
os.chmod(tmp_env, 0o600)
os.replace(tmp_env, env_path)

unit_path = os.path.join(unit_dir, 'veron-bridge.service')
unit_content = """[Unit]
Description=Veron Bridge (Rust Telegram + Veron Reverse Tunnel Daemon)
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
ExecStart=%h/.local/bin/veron-bridge --env %h/.config/veron-bridge/.env daemon
Restart=always
RestartSec=5
Environment=RUST_LOG=info
Environment=PATH=%h/.local/bin:/usr/local/bin:/usr/bin:/bin

[Install]
WantedBy=default.target
"""
with open(unit_path, 'w', encoding='utf-8') as f:
    f.write(unit_content)

version = None
try:
    r = subprocess.run([bin_path, 'version'], capture_output=True, text=True, timeout=5)
    if r.returncode == 0:
        version = r.stdout.strip()
except Exception:
    pass

subprocess.run(['systemctl', '--user', 'daemon-reload'], capture_output=True, text=True, timeout=15)
subprocess.run(['systemctl', '--user', 'enable', 'veron-bridge.service'], capture_output=True, text=True, timeout=15)
if start_service:
    subprocess.run(['systemctl', '--user', 'restart', 'veron-bridge.service'], capture_output=True, text=True, timeout=20)
try:
    subprocess.run(['loginctl', 'enable-linger'], capture_output=True, text=True, timeout=10)
except Exception:
    pass

active = 'unknown'
try:
    r = subprocess.run(['systemctl', '--user', 'is-active', 'veron-bridge.service'], capture_output=True, text=True, timeout=5)
    active = (r.stdout or r.stderr or 'unknown').strip()
except Exception:
    pass

print(json.dumps({
    "ok": True,
    "version": version,
    "service_active": active,
    "env_path": env_path,
    "service_path": unit_path,
}))
"#;

    let output = run_remote_python(server, script, Some(&stdin_bytes))
        .map_err(|e| VeronError::bad_gateway(format!("SSH error: {}", e)))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(VeronError::bad_gateway(if stderr.is_empty() {
            "Failed to install veron-bridge on remote server".to_string()
        } else {
            format!("SSH install failed: {}", stderr)
        }));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str::<serde_json::Value>(stdout.trim()).map_err(|e| {
        VeronError::bad_gateway(format!("Invalid install response from server: {}", e))
    })
}

pub async fn get_server_bridge_status_handler(
    Path(id): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<BridgeStatusResponse>, VeronError> {
    let server = state
        .manager
        .get_server(&id)
        .ok_or_else(|| VeronError::not_found("Server not found"))?;

    let local_bin = resolve_local_bridge_binary();
    let local_binary_size = local_bin
        .as_ref()
        .and_then(|p| std::fs::metadata(p).ok())
        .map(|m| m.len());

    let remote = tokio::task::spawn_blocking(move || inspect_remote_bridge(&server))
        .await
        .map_err(|e| VeronError::internal(e.to_string()))??;

    Ok(Json(BridgeStatusResponse {
        server_id: id,
        installed: remote["installed"].as_bool().unwrap_or(false),
        version: remote["version"].as_str().map(|s| s.to_string()),
        env_exists: remote["env_exists"].as_bool().unwrap_or(false),
        service_active: remote["service_active"]
            .as_str()
            .unwrap_or("unknown")
            .to_string(),
        service_enabled: remote["service_enabled"].as_bool().unwrap_or(false),
        local_binary_available: local_bin.is_some(),
        local_binary_size,
    }))
}

pub async fn install_server_bridge_handler(
    Path(id): Path<String>,
    State(state): State<AppState>,
    Json(payload): Json<Option<InstallBridgePayload>>,
) -> Result<Json<InstallBridgeResponse>, VeronError> {
    let server = state
        .manager
        .get_server(&id)
        .ok_or_else(|| VeronError::not_found("Server not found"))?;

    let bin_path = resolve_local_bridge_binary().ok_or_else(|| {
        VeronError::bad_request(
            "Prebuilt Linux veron-bridge binary not found. Build it with `cargo build --release` in veron-bridge/ or set VERON_BRIDGE_BIN.",
        )
    })?;
    let binary_bytes = std::fs::read(&bin_path)
        .map_err(|e| VeronError::internal(format!("Failed to read veron-bridge binary: {}", e)))?;

    let p = payload.unwrap_or_default();
    let pin_configs = p.pin_configs.unwrap_or(true);
    let server_clone = server.clone();

    let remote =
        tokio::task::spawn_blocking(move || deploy_remote_bridge(&server_clone, &binary_bytes, &p))
            .await
            .map_err(|e| VeronError::internal(e.to_string()))??;

    let mut pinned_config_id: Option<String> = None;
    if pin_configs {
        let existing = state.manager.get_configs().into_iter().find(|c| {
            c.server_id.as_deref() == Some(server.id.as_str())
                && c.path.trim() == "~/.config/veron-bridge/.env"
        });
        if let Some(cfg) = existing {
            pinned_config_id = Some(cfg.id);
        } else {
            let saved = state.manager.save_config(NamedConfig {
                id: String::new(),
                name: format!("{} · veron-bridge .env", server.name),
                server_id: Some(server.id.clone()),
                path: "~/.config/veron-bridge/.env".to_string(),
                format: "dotenv".to_string(),
                is_secret: true,
                restart_service: Some("veron-bridge.service".to_string()),
                restart_user_unit: true,
                description: Some("Telegram & Veron bridge environment variables".to_string()),
            });
            pinned_config_id = Some(saved.id);
        }
    }

    let version = remote["version"].as_str().map(|s| s.to_string());
    let service_active = remote["service_active"]
        .as_str()
        .unwrap_or("unknown")
        .to_string();

    Ok(Json(InstallBridgeResponse {
        success: true,
        version: version.clone(),
        service_active: service_active.clone(),
        env_path: remote["env_path"]
            .as_str()
            .unwrap_or("~/.config/veron-bridge/.env")
            .to_string(),
        service_path: remote["service_path"]
            .as_str()
            .unwrap_or("~/.config/systemd/user/veron-bridge.service")
            .to_string(),
        pinned_config_id,
        message: format!(
            "Installed {} (service: {})",
            version.as_deref().unwrap_or("veron-bridge"),
            service_active
        ),
    }))
}
