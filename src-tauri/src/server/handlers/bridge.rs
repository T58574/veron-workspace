use crate::remote_exec::{
    bridge_instructions_block, run_remote_python, sync_remote_gemini_md_block,
};
use crate::server::{AppState, VeronError};
use crate::session::paths::VeronPaths;
use crate::session::{NamedConfig, RemoteServer};
use axum::{
    extract::{Path, State},
    Json,
};
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path as StdPath, PathBuf};
use std::time::Duration;

const BRIDGE_GITHUB_REPO: &str = "T58574/veron-bridge";
const WORKSPACE_GITHUB_REPO: &str = "T58574/veron-workspace";
const BRIDGE_ARCHIVE_NAME: &str = "veron-bridge-x86_64-unknown-linux-gnu.tar.gz";
const MAX_BRIDGE_ARCHIVE_BYTES: usize = 64 * 1024 * 1024;
const MAX_BRIDGE_BINARY_BYTES: usize = 50 * 1024 * 1024;
const MIN_AGY_TIMEOUT_SECS: u64 = 30;
const MAX_AGY_TIMEOUT_SECS: u64 = 3600;

fn default_bot_lang() -> String {
    "en".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeEnvSummary {
    pub has_bot_token: bool,
    pub has_groq_key: bool,
    pub allowed_user_ids: String,
    pub owner_chat_id: String,
    pub agy_timeout_seconds: Option<u64>,
    #[serde(default = "default_bot_lang")]
    pub bot_lang: String,
    #[serde(default)]
    pub telegram_topics_enabled: bool,
}

impl Default for BridgeEnvSummary {
    fn default() -> Self {
        Self {
            has_bot_token: false,
            has_groq_key: false,
            allowed_user_ids: String::new(),
            owner_chat_id: String::new(),
            agy_timeout_seconds: None,
            bot_lang: default_bot_lang(),
            telegram_topics_enabled: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeStatusResponse {
    pub server_id: String,
    pub installed: bool,
    pub mind_installed: bool,
    pub version: Option<String>,
    pub env_exists: bool,
    pub env_summary: BridgeEnvSummary,
    pub service_active: String,
    pub service_enabled: bool,
    pub local_binary_available: bool,
    pub local_binary_size: Option<u64>,
    pub binary_source: String,
    pub release_tag: String,
    pub github_download_available: bool,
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
    pub groq_api_key: Option<String>,
    #[serde(default)]
    pub agy_timeout_seconds: Option<u64>,
    #[serde(default)]
    pub bot_lang: Option<String>,
    #[serde(default)]
    pub telegram_topics_enabled: Option<bool>,
    #[serde(default)]
    pub start_service: Option<bool>,
    #[serde(default)]
    pub pin_configs: Option<bool>,
    #[serde(default)]
    pub force_download: Option<bool>,
    #[serde(default)]
    pub install_agent_instructions: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallBridgeResponse {
    pub success: bool,
    pub version: Option<String>,
    pub mind_installed: bool,
    pub binary_source: String,
    pub service_active: String,
    pub env_path: String,
    pub service_path: String,
    pub pinned_config_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_instructions_path: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestartBridgeResponse {
    pub success: bool,
    pub service_active: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeLogsResponse {
    pub service_active: String,
    pub logs: String,
}

struct LocalBridgeBundle {
    bridge_path: PathBuf,
    mind_path: Option<PathBuf>,
    source: &'static str,
}

struct BridgeBytesBundle {
    bridge_bytes: Vec<u8>,
    mind_bytes: Option<Vec<u8>>,
    source: &'static str,
}

fn release_tag() -> String {
    format!("v{}", env!("CARGO_PKG_VERSION"))
}

fn is_linux_elf_bytes(bytes: &[u8]) -> bool {
    bytes.len() >= 4 && bytes[..4] == *b"\x7fELF"
}

fn is_linux_elf(path: &StdPath) -> bool {
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).is_ok() && magic == *b"\x7fELF"
}

fn find_sibling_mind(bridge_path: &StdPath) -> Option<PathBuf> {
    let sibling = bridge_path.parent()?.join("veron-mind");
    if sibling.is_file() && is_linux_elf(&sibling) {
        Some(sibling)
    } else {
        None
    }
}

/// Locates a prebuilt Linux ELF `veron-bridge` binary (and optional sibling `veron-mind`) on this host.
fn resolve_local_bridge_bundle(paths: &VeronPaths) -> Option<LocalBridgeBundle> {
    if let Ok(explicit) = std::env::var("VERON_BRIDGE_BIN") {
        let p = PathBuf::from(explicit.trim());
        if p.is_file() && is_linux_elf(&p) {
            let mind_path = find_sibling_mind(&p);
            return Some(LocalBridgeBundle {
                bridge_path: p,
                mind_path,
                source: "local",
            });
        }
    }

    let mut candidates: Vec<(PathBuf, &'static str)> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push((dir.join("resources").join("veron-bridge"), "bundled"));
            candidates.push((dir.join("veron-bridge"), "bundled"));
            candidates.push((dir.join("veron-bridge-linux-x86_64"), "bundled"));
        }
    }

    let cached_dir = paths.bridge_cache().join(release_tag());
    candidates.push((cached_dir.join("veron-bridge"), "cached"));

    if let Ok(cwd) = std::env::current_dir() {
        candidates.push((cwd.join("veron-bridge-linux-x86_64"), "local"));
        candidates.push((
            cwd.join("../veron-bridge/target/x86_64-unknown-linux-musl/release/veron-bridge"),
            "local",
        ));
        candidates.push((
            cwd.join("../veron-bridge/target/x86_64-unknown-linux-gnu/release/veron-bridge"),
            "local",
        ));
        candidates.push((
            cwd.join("../veron-bridge/target/release/veron-bridge"),
            "local",
        ));
        candidates.push((cwd.join("dist-bridge/veron-bridge"), "local"));
        candidates.push((cwd.join("dist/veron-bridge"), "local"));
    }

    candidates.into_iter().find_map(|(p, source)| {
        if p.is_file() && is_linux_elf(&p) {
            let mind_path = find_sibling_mind(&p);
            Some(LocalBridgeBundle {
                bridge_path: p,
                mind_path,
                source,
            })
        } else {
            None
        }
    })
}

/// Parses a `sha256sum`-formatted file and returns the 64-char lowercase hex digest for `filename`.
pub(crate) fn parse_sha256sums_entry(contents: &str, filename: &str) -> Option<String> {
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let hash = parts.next()?.trim();
        let name = parts
            .next()?
            .trim()
            .trim_start_matches('*')
            .trim_start_matches("./");
        if name == filename && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

/// Extracts `veron-bridge` and optional `veron-mind` Linux ELF binaries from a `.tar.gz` archive.
pub(crate) fn extract_bridge_tar_gz(
    archive_bytes: &[u8],
) -> Result<(Vec<u8>, Option<Vec<u8>>), String> {
    let gz = flate2::read::GzDecoder::new(archive_bytes);
    let mut archive = tar::Archive::new(gz);
    let entries = archive
        .entries()
        .map_err(|e| format!("Failed to read bridge archive: {}", e))?;

    let mut bridge_bytes: Option<Vec<u8>> = None;
    let mut mind_bytes: Option<Vec<u8>> = None;

    for entry_res in entries {
        let mut entry = entry_res.map_err(|e| format!("Corrupt entry in bridge archive: {}", e))?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let name = {
            let path = entry
                .path()
                .map_err(|e| format!("Invalid path in bridge archive: {}", e))?;
            let Some(n) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if n != "veron-bridge" && n != "veron-mind" {
                continue;
            }
            n.to_string()
        };
        let declared_size = entry.header().size().unwrap_or(0);
        if declared_size > MAX_BRIDGE_BINARY_BYTES as u64 {
            return Err(format!("Archive entry {} exceeds size limit", name));
        }

        let mut buf = Vec::new();
        entry
            .by_ref()
            .take((MAX_BRIDGE_BINARY_BYTES + 1) as u64)
            .read_to_end(&mut buf)
            .map_err(|e| format!("Failed to read {} from archive: {}", name, e))?;
        if buf.len() > MAX_BRIDGE_BINARY_BYTES {
            return Err(format!("Archive entry {} exceeds size limit", name));
        }
        if !is_linux_elf_bytes(&buf) {
            return Err(format!(
                "Archive entry {} is not a valid Linux ELF binary",
                name
            ));
        }

        if name == "veron-bridge" {
            bridge_bytes = Some(buf);
        } else {
            mind_bytes = Some(buf);
        }
    }

    let bridge = bridge_bytes
        .ok_or_else(|| "Bridge archive does not contain a veron-bridge binary".to_string())?;
    Ok((bridge, mind_bytes))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{:02x}", b);
    }
    out
}

async fn download_release_pair(
    client: &reqwest::Client,
    base_url: &str,
) -> Result<Option<(Vec<u8>, String)>, VeronError> {
    let archive_url = format!("{}/{}", base_url, BRIDGE_ARCHIVE_NAME);
    let sums_url = format!("{}/SHA256SUMS.txt", base_url);

    let archive_resp = client.get(&archive_url).send().await.map_err(|e| {
        VeronError::bad_gateway(format!(
            "Failed to download veron-bridge from GitHub Releases: {}",
            e
        ))
    })?;

    if archive_resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !archive_resp.status().is_success() {
        return Err(VeronError::bad_gateway(format!(
            "GitHub Releases returned HTTP {} for {}",
            archive_resp.status(),
            BRIDGE_ARCHIVE_NAME
        )));
    }
    if let Some(len) = archive_resp.content_length() {
        if len > MAX_BRIDGE_ARCHIVE_BYTES as u64 {
            return Err(VeronError::bad_gateway(
                "Downloaded bridge archive exceeds maximum allowed size",
            ));
        }
    }
    let archive_bytes = archive_resp
        .bytes()
        .await
        .map_err(|e| VeronError::bad_gateway(format!("Failed to read bridge archive: {}", e)))?;
    if archive_bytes.len() > MAX_BRIDGE_ARCHIVE_BYTES {
        return Err(VeronError::bad_gateway(
            "Downloaded bridge archive exceeds maximum allowed size",
        ));
    }

    let sums_resp = client.get(&sums_url).send().await.map_err(|e| {
        VeronError::bad_gateway(format!(
            "Failed to download SHA256SUMS.txt from GitHub Releases: {}",
            e
        ))
    })?;
    if !sums_resp.status().is_success() {
        return Err(VeronError::bad_gateway(format!(
            "GitHub Releases returned HTTP {} for SHA256SUMS.txt",
            sums_resp.status()
        )));
    }
    let sums_text = sums_resp
        .text()
        .await
        .map_err(|e| VeronError::bad_gateway(format!("Failed to read SHA256SUMS.txt: {}", e)))?;

    Ok(Some((archive_bytes.to_vec(), sums_text)))
}

async fn download_and_cache_bridge_bundle(
    paths: &VeronPaths,
) -> Result<BridgeBytesBundle, VeronError> {
    let tag = release_tag();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(90))
        .user_agent(format!("veron-desktop/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| VeronError::internal(format!("Failed to initialize HTTP client: {}", e)))?;

    let candidate_bases = [
        format!(
            "https://github.com/{}/releases/latest/download",
            BRIDGE_GITHUB_REPO
        ),
        format!(
            "https://github.com/{}/releases/download/{}",
            WORKSPACE_GITHUB_REPO, tag
        ),
        format!(
            "https://github.com/{}/releases/latest/download",
            WORKSPACE_GITHUB_REPO
        ),
    ];

    let mut downloaded = None;
    for base_url in &candidate_bases {
        if let Some(pair) = download_release_pair(&client, base_url).await? {
            downloaded = Some(pair);
            break;
        }
    }
    let (archive_bytes, sums_text) = downloaded.ok_or_else(|| {
        VeronError::bad_gateway(
            "Linux veron-bridge release archive was not found on GitHub Releases.",
        )
    })?;

    let expected_hash =
        parse_sha256sums_entry(&sums_text, BRIDGE_ARCHIVE_NAME).ok_or_else(|| {
            VeronError::bad_gateway(
                "SHA256SUMS.txt does not contain a checksum for veron-bridge archive.",
            )
        })?;
    let actual_hash = sha256_hex(&archive_bytes);
    if actual_hash != expected_hash {
        return Err(VeronError::bad_gateway(
            "SHA-256 verification failed for downloaded veron-bridge archive.",
        ));
    }

    let (bridge_bytes, mind_bytes) =
        extract_bridge_tar_gz(&archive_bytes).map_err(VeronError::bad_gateway)?;

    // Cache verified binaries locally so subsequent deploys are instant and work offline.
    let cache_dir = paths.bridge_cache().join(&tag);
    if std::fs::create_dir_all(&cache_dir).is_ok() {
        let tmp_bridge = cache_dir.join(format!(".veron-bridge.tmp.{}", uuid::Uuid::new_v4()));
        if std::fs::write(&tmp_bridge, &bridge_bytes).is_ok() {
            let _ = std::fs::rename(&tmp_bridge, cache_dir.join("veron-bridge"));
        }
        if let Some(ref mind) = mind_bytes {
            let tmp_mind = cache_dir.join(format!(".veron-mind.tmp.{}", uuid::Uuid::new_v4()));
            if std::fs::write(&tmp_mind, mind).is_ok() {
                let _ = std::fs::rename(&tmp_mind, cache_dir.join("veron-mind"));
            }
        }
    }

    Ok(BridgeBytesBundle {
        bridge_bytes,
        mind_bytes,
        source: "github",
    })
}

async fn load_bridge_bundle(
    paths: &VeronPaths,
    force_download: bool,
) -> Result<BridgeBytesBundle, VeronError> {
    if !force_download {
        if let Some(local) = resolve_local_bridge_bundle(paths) {
            let bridge_bytes = std::fs::read(&local.bridge_path).map_err(|e| {
                VeronError::internal(format!("Failed to read veron-bridge binary: {}", e))
            })?;
            let mind_bytes = local.mind_path.as_ref().and_then(|p| std::fs::read(p).ok());
            return Ok(BridgeBytesBundle {
                bridge_bytes,
                mind_bytes,
                source: local.source,
            });
        }
    }

    download_and_cache_bridge_bundle(paths).await
}

fn inspect_remote_bridge(server: &RemoteServer) -> Result<serde_json::Value, VeronError> {
    let script = r#"
import json, os, subprocess

bin_path = os.path.expanduser('~/.local/bin/veron-bridge')
mind_path = os.path.expanduser('~/.local/bin/veron-mind')
env_path = os.path.expanduser('~/.config/veron-bridge/.env')
installed = os.path.isfile(bin_path) and os.access(bin_path, os.X_OK)
mind_installed = os.path.isfile(mind_path) and os.access(mind_path, os.X_OK)
version = None
if installed:
    try:
        r = subprocess.run([bin_path, 'version'], capture_output=True, text=True, timeout=5)
        if r.returncode == 0:
            version = r.stdout.strip()
    except Exception:
        pass

env_summary = {
    "has_bot_token": False,
    "has_groq_key": False,
    "allowed_user_ids": "",
    "owner_chat_id": "",
    "agy_timeout_seconds": None,
    "bot_lang": "en",
    "telegram_topics_enabled": False,
}
env_exists = os.path.isfile(env_path)
if env_exists:
    try:
        with open(env_path, 'r', encoding='utf-8', errors='replace') as f:
            for raw in f:
                line = raw.strip()
                if not line or line.startswith('#') or '=' not in line:
                    continue
                k, v = line.split('=', 1)
                k = k.strip()
                v = v.strip().strip('"').strip("'")
                if k == 'TELEGRAM_BOT_TOKEN':
                    env_summary['has_bot_token'] = bool(v)
                elif k == 'GROQ_API_KEY':
                    env_summary['has_groq_key'] = bool(v)
                elif k == 'ALLOWED_USER_IDS':
                    env_summary['allowed_user_ids'] = v
                elif k == 'OWNER_CHAT_ID':
                    env_summary['owner_chat_id'] = v
                elif k == 'AGY_TIMEOUT_SECONDS':
                    try:
                        env_summary['agy_timeout_seconds'] = int(v)
                    except ValueError:
                        pass
                elif k == 'BOT_LANG':
                    lv = v.lower()
                    if lv in ('ru', 'rus', 'russian'):
                        env_summary['bot_lang'] = 'ru'
                    elif lv in ('en', 'eng', 'english'):
                        env_summary['bot_lang'] = 'en'
                elif k == 'TELEGRAM_TOPICS_ENABLED':
                    lv = v.lower()
                    env_summary['telegram_topics_enabled'] = lv in ('1', 'true', 'yes', 'on')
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
    "mind_installed": mind_installed,
    "version": version,
    "env_exists": env_exists,
    "env_summary": env_summary,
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
    bundle: &BridgeBytesBundle,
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
    if let Some(ref groq) = payload.groq_api_key {
        if !groq.trim().is_empty() {
            env_updates.insert(
                "GROQ_API_KEY".to_string(),
                serde_json::Value::String(sanitize_env("GROQ_API_KEY", groq)?),
            );
        }
    }
    if let Some(timeout) = payload.agy_timeout_seconds {
        if !(MIN_AGY_TIMEOUT_SECS..=MAX_AGY_TIMEOUT_SECS).contains(&timeout) {
            return Err(VeronError::bad_request(format!(
                "AGY_TIMEOUT_SECONDS must be between {} and {}",
                MIN_AGY_TIMEOUT_SECS, MAX_AGY_TIMEOUT_SECS
            )));
        }
        env_updates.insert(
            "AGY_TIMEOUT_SECONDS".to_string(),
            serde_json::Value::String(timeout.to_string()),
        );
    }
    if let Some(ref raw_lang) = payload.bot_lang {
        let normalized = raw_lang.trim().to_ascii_lowercase();
        if !normalized.is_empty() {
            let code = match normalized.as_str() {
                "en" | "english" => "en",
                "ru" | "russian" => "ru",
                _ => {
                    return Err(VeronError::bad_request("BOT_LANG must be 'en' or 'ru'"));
                }
            };
            env_updates.insert(
                "BOT_LANG".to_string(),
                serde_json::Value::String(code.to_string()),
            );
        }
    }
    if let Some(topics_enabled) = payload.telegram_topics_enabled {
        env_updates.insert(
            "TELEGRAM_TOPICS_ENABLED".to_string(),
            serde_json::Value::String(if topics_enabled { "true" } else { "false" }.to_string()),
        );
    }

    let mind_b64 = bundle
        .mind_bytes
        .as_ref()
        .map(|b| base64::engine::general_purpose::STANDARD.encode(b));

    let stdin_json = serde_json::json!({
        "binary_b64": base64::engine::general_purpose::STANDARD.encode(&bundle.bridge_bytes),
        "mind_b64": mind_b64,
        "env_updates": env_updates,
        "start_service": payload.start_service.unwrap_or(true),
    });
    let stdin_bytes = serde_json::to_vec(&stdin_json)
        .map_err(|e| VeronError::internal(format!("Failed to serialize deploy payload: {}", e)))?;

    let script = r#"
import base64, json, os, subprocess, sys, uuid

payload = json.loads(sys.stdin.read())
raw_bin = base64.b64decode(payload['binary_b64'])
mind_b64 = payload.get('mind_b64')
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

def install_exec(name, data):
    target = os.path.join(bin_dir, name)
    tmp = os.path.join(bin_dir, f'.{name}.tmp.{uuid.uuid4().hex}')
    with open(tmp, 'wb') as f:
        f.write(data)
        f.flush()
        os.fsync(f.fileno())
    os.chmod(tmp, 0o755)
    os.replace(tmp, target)
    return target

bin_path = install_exec('veron-bridge', raw_bin)
mind_installed = False
if mind_b64:
    install_exec('veron-mind', base64.b64decode(mind_b64))
    mind_installed = True
else:
    mind_path = os.path.join(bin_dir, 'veron-mind')
    mind_installed = os.path.isfile(mind_path) and os.access(mind_path, os.X_OK)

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
        'BOT_LANG=en',
        'TELEGRAM_TOPICS_ENABLED=false',
        'AGY_TIMEOUT_SECONDS=600',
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
    "mind_installed": mind_installed,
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

fn restart_remote_bridge(server: &RemoteServer) -> Result<String, VeronError> {
    let script = r#"
import json, subprocess

subprocess.run(['systemctl', '--user', 'daemon-reload'], capture_output=True, text=True, timeout=15)
res = subprocess.run(['systemctl', '--user', 'restart', 'veron-bridge.service'], capture_output=True, text=True, timeout=20)
active = 'unknown'
try:
    r = subprocess.run(['systemctl', '--user', 'is-active', 'veron-bridge.service'], capture_output=True, text=True, timeout=5)
    active = (r.stdout or r.stderr or 'unknown').strip()
except Exception:
    pass

print(json.dumps({
    "ok": res.returncode == 0,
    "stderr": (res.stderr or '').strip(),
    "service_active": active,
}))
"#;

    let output = run_remote_python(server, script, None)
        .map_err(|e| VeronError::bad_gateway(format!("SSH error: {}", e)))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(VeronError::bad_gateway(if stderr.is_empty() {
            "Failed to restart veron-bridge.service".to_string()
        } else {
            format!("SSH restart failed: {}", stderr)
        }));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim())
        .map_err(|e| VeronError::bad_gateway(format!("Invalid restart response: {}", e)))?;
    if !parsed["ok"].as_bool().unwrap_or(false) {
        let err = parsed["stderr"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("systemctl restart failed");
        return Err(VeronError::bad_gateway(err));
    }

    Ok(parsed["service_active"]
        .as_str()
        .unwrap_or("unknown")
        .to_string())
}

fn fetch_remote_bridge_logs(server: &RemoteServer) -> Result<BridgeLogsResponse, VeronError> {
    let script = r#"
import json, subprocess

active = 'unknown'
try:
    r = subprocess.run(['systemctl', '--user', 'is-active', 'veron-bridge.service'], capture_output=True, text=True, timeout=5)
    active = (r.stdout or r.stderr or 'unknown').strip()
except Exception:
    pass

logs = ''
try:
    r = subprocess.run(['journalctl', '--user', '-u', 'veron-bridge.service', '-n', '80', '--no-pager'], capture_output=True, text=True, timeout=10)
    logs = (r.stdout or r.stderr or '').strip()
except Exception as e:
    logs = f'Failed to read journalctl: {e}'

print(json.dumps({
    "service_active": active,
    "logs": logs,
}))
"#;

    let output = run_remote_python(server, script, None)
        .map_err(|e| VeronError::bad_gateway(format!("SSH error: {}", e)))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(VeronError::bad_gateway(if stderr.is_empty() {
            "Failed to read veron-bridge logs".to_string()
        } else {
            format!("SSH logs failed: {}", stderr)
        }));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim())
        .map_err(|e| VeronError::bad_gateway(format!("Invalid logs response: {}", e)))?;
    Ok(BridgeLogsResponse {
        service_active: parsed["service_active"]
            .as_str()
            .unwrap_or("unknown")
            .to_string(),
        logs: parsed["logs"].as_str().unwrap_or("").to_string(),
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

    let local_bundle = resolve_local_bridge_bundle(state.manager.paths());
    let local_binary_size = local_bundle
        .as_ref()
        .and_then(|b| std::fs::metadata(&b.bridge_path).ok())
        .map(|m| m.len());
    let binary_source = local_bundle
        .as_ref()
        .map(|b| b.source)
        .unwrap_or("github")
        .to_string();

    let remote = tokio::task::spawn_blocking(move || inspect_remote_bridge(&server))
        .await
        .map_err(|e| VeronError::internal(e.to_string()))??;

    let env_summary: BridgeEnvSummary =
        serde_json::from_value(remote["env_summary"].clone()).unwrap_or_default();

    Ok(Json(BridgeStatusResponse {
        server_id: id,
        installed: remote["installed"].as_bool().unwrap_or(false),
        mind_installed: remote["mind_installed"].as_bool().unwrap_or(false),
        version: remote["version"].as_str().map(|s| s.to_string()),
        env_exists: remote["env_exists"].as_bool().unwrap_or(false),
        env_summary,
        service_active: remote["service_active"]
            .as_str()
            .unwrap_or("unknown")
            .to_string(),
        service_enabled: remote["service_enabled"].as_bool().unwrap_or(false),
        local_binary_available: local_bundle.is_some(),
        local_binary_size,
        binary_source,
        release_tag: release_tag(),
        github_download_available: true,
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

    let p = payload.unwrap_or_default();
    let pin_configs = p.pin_configs.unwrap_or(true);
    let force_download = p.force_download.unwrap_or(false);
    let install_instructions = p.install_agent_instructions.unwrap_or(true);

    let bundle = load_bridge_bundle(state.manager.paths(), force_download).await?;
    let binary_source = bundle.source.to_string();
    let server_clone = server.clone();

    let remote =
        tokio::task::spawn_blocking(move || deploy_remote_bridge(&server_clone, &bundle, &p))
            .await
            .map_err(|e| VeronError::internal(e.to_string()))??;

    let agent_instructions_path = if install_instructions {
        let srv_docs = server.clone();
        match tokio::task::spawn_blocking(move || {
            sync_remote_gemini_md_block(&srv_docs, "bridge", Some(bridge_instructions_block()))
        })
        .await
        {
            Ok(Ok(path)) => Some(path),
            Ok(Err(err)) => {
                tracing::warn!(server = %server.name, error = %err, "Failed to update remote GEMINI.md bridge block");
                None
            }
            Err(err) => {
                tracing::warn!(server = %server.name, error = %err, "GEMINI.md sync task failed");
                None
            }
        }
    } else {
        None
    };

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
    let mind_installed = remote["mind_installed"].as_bool().unwrap_or(false);
    let service_active = remote["service_active"]
        .as_str()
        .unwrap_or("unknown")
        .to_string();

    Ok(Json(InstallBridgeResponse {
        success: true,
        version: version.clone(),
        mind_installed,
        binary_source,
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
        agent_instructions_path,
        message: format!(
            "Installed {} (service: {})",
            version.as_deref().unwrap_or("veron-bridge"),
            service_active
        ),
    }))
}

pub async fn restart_server_bridge_handler(
    Path(id): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<RestartBridgeResponse>, VeronError> {
    let server = state
        .manager
        .get_server(&id)
        .ok_or_else(|| VeronError::not_found("Server not found"))?;

    let service_active = tokio::task::spawn_blocking(move || restart_remote_bridge(&server))
        .await
        .map_err(|e| VeronError::internal(e.to_string()))??;

    Ok(Json(RestartBridgeResponse {
        success: true,
        message: format!("veron-bridge.service restarted ({})", service_active),
        service_active,
    }))
}

pub async fn get_server_bridge_logs_handler(
    Path(id): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<BridgeLogsResponse>, VeronError> {
    let server = state
        .manager
        .get_server(&id)
        .ok_or_else(|| VeronError::not_found("Server not found"))?;

    let resp = tokio::task::spawn_blocking(move || fetch_remote_bridge_logs(&server))
        .await
        .map_err(|e| VeronError::internal(e.to_string()))??;

    Ok(Json(resp))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;

    #[test]
    fn parses_sha256sums_lines_strictly() {
        let sample = "\
0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  Veron-0.1.10-x64-setup.exe
ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789 *veron-bridge-x86_64-unknown-linux-gnu.tar.gz
";
        let found = parse_sha256sums_entry(sample, BRIDGE_ARCHIVE_NAME).unwrap();
        assert_eq!(
            found,
            "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"
        );
        assert!(parse_sha256sums_entry(sample, "missing.tar.gz").is_none());
        assert!(parse_sha256sums_entry(
            "not-a-hash  veron-bridge-x86_64-unknown-linux-gnu.tar.gz",
            BRIDGE_ARCHIVE_NAME
        )
        .is_none());
    }

    #[test]
    fn extracts_valid_elf_binaries_from_tar_gz() {
        let mut gz_buf = Vec::new();
        {
            let encoder = GzEncoder::new(&mut gz_buf, Compression::default());
            let mut builder = tar::Builder::new(encoder);

            let bridge_elf = b"\x7fELFbridge-payload";
            let mut header = tar::Header::new_gnu();
            header.set_size(bridge_elf.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder
                .append_data(&mut header, "veron-bridge", &bridge_elf[..])
                .unwrap();

            let mind_elf = b"\x7fELFmind-payload";
            let mut mheader = tar::Header::new_gnu();
            mheader.set_size(mind_elf.len() as u64);
            mheader.set_mode(0o755);
            mheader.set_cksum();
            builder
                .append_data(&mut mheader, "veron-mind", &mind_elf[..])
                .unwrap();

            builder.finish().unwrap();
        }

        let (bridge, mind) = extract_bridge_tar_gz(&gz_buf).expect("should extract ELF pair");
        assert_eq!(bridge, b"\x7fELFbridge-payload");
        assert_eq!(mind.as_deref(), Some(&b"\x7fELFmind-payload"[..]));
    }

    #[test]
    fn rejects_non_elf_binary_in_tar_gz() {
        let mut gz_buf = Vec::new();
        {
            let encoder = GzEncoder::new(&mut gz_buf, Compression::default());
            let mut builder = tar::Builder::new(encoder);

            let bad_payload = b"#!/bin/sh\necho nope\n";
            let mut header = tar::Header::new_gnu();
            header.set_size(bad_payload.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder
                .append_data(&mut header, "veron-bridge", &bad_payload[..])
                .unwrap();
            builder.finish().unwrap();
        }

        assert!(extract_bridge_tar_gz(&gz_buf).is_err());
    }
}
