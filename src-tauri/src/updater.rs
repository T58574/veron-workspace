//! Seamless in-app auto-updater for Veron.
//!
//! Checks GitHub Releases `latest.json`, streams downloads with live progress,
//! verifies SHA-256 (always) and Ed25519 signature (when configured), and
//! applies the update seamlessly:
//! - Installer mode (NSIS): launches `Veron-<ver>-x64-setup.exe /S /RESTART`
//! - Portable mode: extracts `veron.new.exe` and runs `--apply-update <pid> <target>`

use crate::session::paths::{InstallMode, VeronPaths};
use base64::Engine;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use futures::StreamExt;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const DEFAULT_MANIFEST_URL: &str =
    "https://github.com/T58574/veron-workspace/releases/latest/download/latest.json";

/// Optional build-time base64 Ed25519 public key for update manifest signature verification.
const COMPILE_TIME_PUBKEY_B64: Option<&str> = option_env!("VERON_UPDATE_PUBKEY");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformAsset {
    pub url: String,
    pub sha256: String,
    #[serde(default)]
    pub signature: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateManifest {
    pub version: String,
    #[serde(default)]
    pub pub_date: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub installer: Option<PlatformAsset>,
    #[serde(default)]
    pub portable: Option<PlatformAsset>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UpdateStatusKind {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Verifying,
    Ready,
    Installing,
    Error,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateStateSnapshot {
    pub status: UpdateStatusKind,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub release_notes: Option<String>,
    pub pub_date: Option<String>,
    pub download_url: Option<String>,
    pub expected_sha256: Option<String>,
    pub signature: Option<String>,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: u8,
    pub ready_path: Option<String>,
    pub install_mode: InstallMode,
    pub error: Option<String>,
    pub last_checked_ts: Option<i64>,
}

impl UpdateStateSnapshot {
    pub fn initial() -> Self {
        Self {
            status: UpdateStatusKind::Idle,
            current_version: CURRENT_VERSION.to_string(),
            latest_version: None,
            release_notes: None,
            pub_date: None,
            download_url: None,
            expected_sha256: None,
            signature: None,
            downloaded_bytes: 0,
            total_bytes: 0,
            percent: 0,
            ready_path: None,
            install_mode: VeronPaths::detect_install_mode(),
            error: None,
            last_checked_ts: None,
        }
    }
}

pub struct UpdaterManager {
    state: Arc<RwLock<UpdateStateSnapshot>>,
    updates_dir: PathBuf,
}

impl UpdaterManager {
    pub fn new(updates_dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&updates_dir);
        Self {
            state: Arc::new(RwLock::new(UpdateStateSnapshot::initial())),
            updates_dir,
        }
    }

    pub fn snapshot(&self) -> UpdateStateSnapshot {
        self.state.read().clone()
    }

    fn manifest_url() -> String {
        std::env::var("VERON_UPDATE_URL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_MANIFEST_URL.to_string())
    }

    /// Checks for a newer Veron release from `latest.json` (with fallback to GitHub Releases API).
    pub async fn check_for_updates(&self) -> UpdateStateSnapshot {
        let (prev_ready_version, prev_ready_path) = {
            let mut st = self.state.write();
            if matches!(
                st.status,
                UpdateStatusKind::Downloading
                    | UpdateStatusKind::Verifying
                    | UpdateStatusKind::Installing
            ) {
                return st.clone();
            }
            let ready_snapshot = if st.status == UpdateStatusKind::Ready {
                (st.latest_version.clone(), st.ready_path.clone())
            } else {
                (None, None)
            };
            st.status = UpdateStatusKind::Checking;
            st.error = None;
            ready_snapshot
        };

        let client = match reqwest::Client::builder()
            .user_agent(format!("Veron/{}", CURRENT_VERSION))
            .timeout(std::time::Duration::from_secs(15))
            .build()
        {
            Ok(c) => c,
            Err(e) => return self.set_error(format!("HTTP client error: {e}")),
        };

        let url = Self::manifest_url();
        let manifest = match fetch_manifest(&client, &url).await {
            Ok(m) => m,
            Err(e) => {
                // Fallback: query GitHub Releases latest API if latest.json isn't published yet.
                match fetch_github_release_fallback(&client).await {
                    Ok(m) => m,
                    Err(_) => return self.set_error(e),
                }
            }
        };

        let now = chrono::Utc::now().timestamp();
        let install_mode = VeronPaths::detect_install_mode();

        if !is_newer_version(CURRENT_VERSION, &manifest.version) {
            let mut st = self.state.write();
            st.status = UpdateStatusKind::UpToDate;
            st.latest_version = Some(manifest.version);
            st.release_notes = manifest.notes;
            st.pub_date = manifest.pub_date;
            st.last_checked_ts = Some(now);
            st.error = None;
            return st.clone();
        }

        let chosen = match install_mode {
            InstallMode::Installer => manifest.installer.or(manifest.portable),
            InstallMode::Portable => manifest.portable.or(manifest.installer),
        };

        let Some(asset) = chosen else {
            return self.set_error("Release manifest has no matching Windows artifact".to_string());
        };

        let already_ready_path = prev_ready_version
            .as_deref()
            .filter(|v| *v == manifest.version.as_str())
            .and(prev_ready_path)
            .filter(|p| Path::new(p).is_file());

        let mut st = self.state.write();
        st.status = if already_ready_path.is_some() {
            UpdateStatusKind::Ready
        } else {
            UpdateStatusKind::Available
        };
        st.latest_version = Some(manifest.version);
        st.release_notes = manifest.notes;
        st.pub_date = manifest.pub_date;
        st.download_url = Some(asset.url);
        st.expected_sha256 = Some(asset.sha256);
        st.signature = asset.signature;
        if let Some(ready_path) = already_ready_path {
            st.percent = 100;
            st.ready_path = Some(ready_path);
        } else {
            st.downloaded_bytes = 0;
            st.total_bytes = 0;
            st.percent = 0;
            st.ready_path = None;
        }
        st.last_checked_ts = Some(now);
        st.error = None;
        st.clone()
    }

    /// Starts streaming download of the available update in the background.
    pub fn start_download(self: &Arc<Self>) -> Result<UpdateStateSnapshot, String> {
        let (url, expected_sha256, signature, version, install_mode) = {
            let mut st = self.state.write();
            if st.status == UpdateStatusKind::Ready {
                return Ok(st.clone());
            }
            if st.status == UpdateStatusKind::Downloading
                || st.status == UpdateStatusKind::Verifying
            {
                return Ok(st.clone());
            }
            let Some(url) = st.download_url.clone() else {
                return Err("No update available to download".to_string());
            };
            let version = st
                .latest_version
                .clone()
                .unwrap_or_else(|| "latest".to_string());
            let expected_sha256 = st.expected_sha256.clone().unwrap_or_default();
            let signature = st.signature.clone();
            let install_mode = st.install_mode;

            st.status = UpdateStatusKind::Downloading;
            st.downloaded_bytes = 0;
            st.total_bytes = 0;
            st.percent = 0;
            st.error = None;
            (url, expected_sha256, signature, version, install_mode)
        };

        let this = self.clone();
        tokio::spawn(async move {
            this.run_download_task(url, expected_sha256, signature, version, install_mode)
                .await;
        });

        Ok(self.snapshot())
    }

    async fn run_download_task(
        &self,
        url: String,
        expected_sha256: String,
        signature: Option<String>,
        version: String,
        install_mode: InstallMode,
    ) {
        let client = match reqwest::Client::builder()
            .user_agent(format!("Veron/{}", CURRENT_VERSION))
            .timeout(std::time::Duration::from_secs(300))
            .build()
        {
            Ok(c) => c,
            Err(e) => {
                self.set_error(format!("HTTP client error: {e}"));
                return;
            }
        };

        let resp = match client.get(&url).send().await {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                self.set_error(format!("Download returned HTTP {}", r.status()));
                return;
            }
            Err(e) => {
                self.set_error(format!("Download failed: {e}"));
                return;
            }
        };

        let total = resp.content_length().unwrap_or(0);
        {
            let mut st = self.state.write();
            st.total_bytes = total;
        }

        let _ = tokio::fs::create_dir_all(&self.updates_dir).await;
        let safe_ver: String = version
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-')
            .collect();
        let ext = if url.ends_with(".zip") { "zip" } else { "exe" };
        let target_path = self.updates_dir.join(format!("Veron-{safe_ver}.{ext}"));
        let tmp_path = target_path.with_extension(format!("{ext}.part"));

        let mut file = match tokio::fs::File::create(&tmp_path).await {
            Ok(f) => f,
            Err(e) => {
                self.set_error(format!("Failed to create staging file: {e}"));
                return;
            }
        };

        let mut hasher = Sha256::new();
        let mut downloaded = 0u64;
        let mut stream = resp.bytes_stream();

        while let Some(chunk_res) = stream.next().await {
            match chunk_res {
                Ok(chunk) => {
                    if let Err(e) = file.write_all(&chunk).await {
                        let _ = tokio::fs::remove_file(&tmp_path).await;
                        self.set_error(format!("Disk write error: {e}"));
                        return;
                    }
                    hasher.update(&chunk);
                    downloaded += chunk.len() as u64;
                    let pct = downloaded
                        .saturating_mul(100)
                        .checked_div(total)
                        .unwrap_or(0)
                        .min(100) as u8;
                    let mut st = self.state.write();
                    st.downloaded_bytes = downloaded;
                    st.percent = pct;
                }
                Err(e) => {
                    let _ = tokio::fs::remove_file(&tmp_path).await;
                    self.set_error(format!("Stream interrupted: {e}"));
                    return;
                }
            }
        }
        let _ = file.flush().await;
        drop(file);

        {
            let mut st = self.state.write();
            st.status = UpdateStatusKind::Verifying;
            st.percent = 100;
        }

        let digest_bytes = hasher.finalize();
        let actual_hex = hex_encode(&digest_bytes);

        let expected = expected_sha256.trim();
        let valid_sha = expected.len() == 64 && expected.chars().all(|c| c.is_ascii_hexdigit());
        if !valid_sha {
            if !cfg!(debug_assertions) {
                let _ = tokio::fs::remove_file(&tmp_path).await;
                self.set_error("Update manifest is missing a valid SHA-256 checksum".to_string());
                return;
            }
        } else if !actual_hex.eq_ignore_ascii_case(expected) {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            self.set_error(format!(
                "SHA-256 mismatch (expected {}, got {})",
                expected, actual_hex
            ));
            return;
        }

        if let Some(pubkey_b64) = COMPILE_TIME_PUBKEY_B64.filter(|s| !s.trim().is_empty()) {
            let Some(ref sig_b64) = signature else {
                let _ = tokio::fs::remove_file(&tmp_path).await;
                self.set_error("Update manifest is missing Ed25519 signature".to_string());
                return;
            };
            if let Err(e) = verify_ed25519_digest(pubkey_b64, sig_b64, &digest_bytes) {
                let _ = tokio::fs::remove_file(&tmp_path).await;
                self.set_error(format!("Signature verification failed: {e}"));
                return;
            }
        }

        let _ = tokio::fs::remove_file(&target_path).await;
        if let Err(e) = tokio::fs::rename(&tmp_path, &target_path).await {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            self.set_error(format!("Failed to finalize staged update: {e}"));
            return;
        }

        // For portable ZIP archives, extract `veron.exe` into `veron-update.exe`.
        let final_path = if install_mode == InstallMode::Portable && ext == "zip" {
            let target_clone = target_path.clone();
            let updates_dir_clone = self.updates_dir.clone();
            match tokio::task::spawn_blocking(move || {
                extract_portable_exe(&target_clone, &updates_dir_clone)
            })
            .await
            {
                Ok(Ok(p)) => p,
                Ok(Err(e)) => {
                    self.set_error(format!("Failed to extract portable update: {e}"));
                    return;
                }
                Err(e) => {
                    self.set_error(format!("Extract task failed: {e}"));
                    return;
                }
            }
        } else {
            target_path
        };

        let mut st = self.state.write();
        st.status = UpdateStatusKind::Ready;
        st.ready_path = Some(final_path.to_string_lossy().to_string());
        st.percent = 100;
        st.error = None;
    }

    /// Launches the verified installer or portable self-replacer so Veron updates
    /// and restarts seamlessly.
    pub fn launch_verified_update(&self) -> Result<(), String> {
        let (ready_path, install_mode) = {
            let mut st = self.state.write();
            if st.status != UpdateStatusKind::Ready {
                return Err("Update is not downloaded and verified yet".to_string());
            }
            let Some(path) = st.ready_path.clone() else {
                return Err("Staged update file path missing".to_string());
            };
            st.status = UpdateStatusKind::Installing;
            (PathBuf::from(path), st.install_mode)
        };

        if !ready_path.is_file() {
            self.set_error("Staged update file no longer exists".to_string());
            return Err("Staged update file no longer exists".to_string());
        }

        match install_mode {
            InstallMode::Installer => {
                let mut cmd = std::process::Command::new(&ready_path);
                cmd.args(["/S", "/RESTART"]);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x00000008 | crate::pty::CREATE_NO_WINDOW);
                }
                if let Err(e) = cmd.spawn() {
                    let msg = format!("Failed to launch installer: {e}");
                    self.set_error(msg.clone());
                    return Err(msg);
                }
            }
            InstallMode::Portable => {
                let current_exe = match std::env::current_exe() {
                    Ok(p) => p,
                    Err(e) => {
                        let msg = format!("Cannot resolve current exe: {e}");
                        self.set_error(msg.clone());
                        return Err(msg);
                    }
                };
                let pid = std::process::id();
                let mut cmd = std::process::Command::new(&ready_path);
                cmd.args([
                    "--apply-update",
                    &pid.to_string(),
                    &current_exe.to_string_lossy(),
                ]);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x00000008 | crate::pty::CREATE_NO_WINDOW);
                }
                if let Err(e) = cmd.spawn() {
                    let msg = format!("Failed to launch portable updater: {e}");
                    self.set_error(msg.clone());
                    return Err(msg);
                }
            }
        }

        Ok(())
    }

    fn set_error(&self, msg: String) -> UpdateStateSnapshot {
        tracing::warn!("Updater error: {}", msg);
        let mut st = self.state.write();
        st.status = UpdateStatusKind::Error;
        st.error = Some(msg);
        st.clone()
    }
}

/// Runs the portable self-replace helper (`veron-new.exe --apply-update <old_pid> <target_exe>`).
pub fn run_portable_apply_update(old_pid: u32, target_exe: &Path) -> Result<(), String> {
    let _ = crate::win_platform::wait_for_pid_exit(old_pid, 15_000);
    std::thread::sleep(std::time::Duration::from_millis(300));

    let self_exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let backup_exe = target_exe.with_extension("exe.old");
    let _ = std::fs::remove_file(&backup_exe);

    if target_exe.exists() {
        std::fs::rename(target_exe, &backup_exe)
            .map_err(|e| format!("Failed to move old binary aside: {e}"))?;
    }

    if let Err(e) = std::fs::copy(&self_exe, target_exe) {
        let _ = std::fs::rename(&backup_exe, target_exe);
        return Err(format!("Failed to copy new binary into place: {e}"));
    }

    let mut cmd = std::process::Command::new(target_exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x00000008);
    }
    let _ = cmd.spawn();
    Ok(())
}

/// Removes leftover `.old` binaries from a completed portable self-update.
pub fn cleanup_previous_update_artifacts(updates_dir: &Path) {
    if let Ok(exe) = std::env::current_exe() {
        let old = exe.with_extension("exe.old");
        if old.exists() {
            let _ = std::fs::remove_file(old);
        }
    }
    if let Ok(entries) = std::fs::read_dir(updates_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                if let Ok(meta) = entry.metadata() {
                    if let Ok(modified) = meta.modified() {
                        if modified.elapsed().unwrap_or_default().as_secs() > 24 * 3600 {
                            let _ = std::fs::remove_file(path);
                        }
                    }
                }
            }
        }
    }
}

async fn fetch_manifest(client: &reqwest::Client, url: &str) -> Result<UpdateManifest, String> {
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Failed to reach update server: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Update manifest returned HTTP {}", resp.status()));
    }
    let text = resp
        .text()
        .await
        .map_err(|e| format!("Failed to read update manifest body: {e}"))?;
    serde_json::from_str::<UpdateManifest>(&text)
        .map_err(|e| format!("Invalid update manifest JSON: {e}"))
}

async fn fetch_github_release_fallback(client: &reqwest::Client) -> Result<UpdateManifest, String> {
    #[derive(Deserialize)]
    struct GhAsset {
        name: String,
        browser_download_url: String,
    }
    #[derive(Deserialize)]
    struct GhRelease {
        tag_name: String,
        body: Option<String>,
        published_at: Option<String>,
        assets: Vec<GhAsset>,
    }

    let resp = client
        .get("https://api.github.com/repos/T58574/veron-workspace/releases/latest")
        .send()
        .await
        .map_err(|e| format!("GitHub API error: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub API HTTP {}", resp.status()));
    }
    let text = resp
        .text()
        .await
        .map_err(|e| format!("Failed to read GitHub release body: {e}"))?;
    let rel: GhRelease =
        serde_json::from_str(&text).map_err(|e| format!("Invalid GitHub release JSON: {e}"))?;

    let mut sha_map = std::collections::HashMap::<String, String>::new();
    if let Some(sums_asset) = rel.assets.iter().find(|a| a.name == "SHA256SUMS.txt") {
        if let Ok(r) = client.get(&sums_asset.browser_download_url).send().await {
            if let Ok(text) = r.text().await {
                for line in text.lines() {
                    let mut parts = line.split_whitespace();
                    if let (Some(hash), Some(name)) = (parts.next(), parts.next()) {
                        sha_map.insert(name.trim_start_matches('*').to_string(), hash.to_string());
                    }
                }
            }
        }
    }

    let installer = rel
        .assets
        .iter()
        .find(|a| a.name.ends_with("-setup.exe"))
        .map(|a| PlatformAsset {
            url: a.browser_download_url.clone(),
            sha256: sha_map.get(&a.name).cloned().unwrap_or_default(),
            signature: None,
        });
    let portable = rel
        .assets
        .iter()
        .find(|a| a.name.ends_with("-portable.zip"))
        .map(|a| PlatformAsset {
            url: a.browser_download_url.clone(),
            sha256: sha_map.get(&a.name).cloned().unwrap_or_default(),
            signature: None,
        });

    Ok(UpdateManifest {
        version: rel.tag_name.trim_start_matches('v').to_string(),
        pub_date: rel.published_at,
        notes: rel.body,
        installer,
        portable,
    })
}

fn extract_portable_exe(zip_path: &Path, dest_dir: &Path) -> Result<PathBuf, String> {
    let f = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().map_err(|e| e.to_string())?.to_lowercase();
        if name.ends_with("veron.exe") {
            let out_path = dest_dir.join("veron-update.exe");
            let mut out = std::fs::File::create(&out_path).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
            return Ok(out_path);
        }
    }
    Err("veron.exe not found inside portable archive".to_string())
}

fn verify_ed25519_digest(
    pubkey_b64: &str,
    sig_b64: &str,
    sha256_digest: &[u8],
) -> Result<(), String> {
    let pk_bytes = base64::engine::general_purpose::STANDARD
        .decode(pubkey_b64.trim())
        .map_err(|e| format!("Invalid public key base64: {e}"))?;
    let pk_arr: [u8; 32] = pk_bytes
        .try_into()
        .map_err(|_| "Public key must be 32 bytes".to_string())?;
    let verifying_key =
        VerifyingKey::from_bytes(&pk_arr).map_err(|e| format!("Invalid Ed25519 key: {e}"))?;

    let sig_bytes = base64::engine::general_purpose::STANDARD
        .decode(sig_b64.trim())
        .map_err(|e| format!("Invalid signature base64: {e}"))?;
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| "Signature must be 64 bytes".to_string())?;
    let signature = Signature::from_bytes(&sig_arr);

    verifying_key
        .verify(sha256_digest, &signature)
        .map_err(|_| "Ed25519 signature mismatch".to_string())
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{:02x}", b);
    }
    s
}

/// Compares two semantic version strings (ignoring leading `v`).
/// Returns `true` strictly when `candidate` is newer than `current`.
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let parse = |raw: &str| -> (u64, u64, u64, bool) {
        let clean = raw.trim().trim_start_matches('v');
        let (core, is_pre) = match clean.split_once('-') {
            Some((c, _)) => (c, true),
            None => (clean, false),
        };
        let mut parts = core.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
        let major = parts.next().unwrap_or(0);
        let minor = parts.next().unwrap_or(0);
        let patch = parts.next().unwrap_or(0);
        (major, minor, patch, is_pre)
    };

    let (cmaj, cmin, cpat, cpre) = parse(current);
    let (nmaj, nmin, npat, npre) = parse(candidate);

    match (nmaj, nmin, npat).cmp(&(cmaj, cmin, cpat)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => cpre && !npre,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_major_minor_patch_and_prerelease() {
        assert!(is_newer_version("0.1.11", "0.1.12"));
        assert!(is_newer_version("0.1.11", "v0.2.0"));
        assert!(is_newer_version("0.1.11", "1.0.0"));
        assert!(is_newer_version("0.2.0-beta.1", "0.2.0"));
        assert!(!is_newer_version("0.1.11", "0.1.11"));
        assert!(!is_newer_version("0.1.11", "v0.1.11"));
        assert!(!is_newer_version("0.2.0", "0.1.99"));
        assert!(!is_newer_version("0.2.0", "0.2.0-rc.1"));
    }
}
