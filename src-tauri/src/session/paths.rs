//! The layout of the Veron data directory and legacy migration.
//!
//! Previously Veron resolved `.veron` relative to `std::env::current_dir()`,
//! which caused data to appear "lost" whenever the working directory differed
//! between launches (for example NSIS finish-page launch from `resources/` vs
//! Start Menu shortcut from `Veron/`).
//!
//! `VeronPaths::resolve` now anchors all state to a single canonical per-user
//! directory (unless explicitly overridden via `--data-dir`, `VERON_DATA_DIR`,
//! or a `veron.portable` marker next to the executable) and merges any legacy
//! `.veron` directories once on startup without dropping data.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// How Veron is currently installed/running.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallMode {
    Installer,
    Portable,
}

/// The files and directories of the Veron data root.
#[derive(Clone, Debug)]
pub struct VeronPaths {
    root: PathBuf,
}

impl VeronPaths {
    /// The layout inside `root`.
    pub fn in_dir(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Legacy cwd-relative layout (retained for tests and migration helpers).
    #[allow(dead_code)]
    pub fn from_cwd() -> Self {
        let root = std::env::current_dir()
            .map(|p| p.join(".veron"))
            .unwrap_or_else(|_| PathBuf::from(".veron"));
        Self::in_dir(root)
    }

    /// Resolves the canonical per-user Veron data directory.
    ///
    /// Priority:
    /// 1. Explicit CLI override (`--data-dir`)
    /// 2. `VERON_DATA_DIR` environment variable
    /// 3. Portable marker `<exe_dir>/veron.portable` -> `<exe_dir>/.veron`
    /// 4. OS per-user data dir:
    ///    - Windows: `%LOCALAPPDATA%\Veron\data`
    ///    - macOS: `~/Library/Application Support/Veron`
    ///    - Linux: `$XDG_DATA_HOME/veron` or `~/.local/share/veron`
    pub fn resolve(explicit_override: Option<PathBuf>) -> Self {
        if let Some(dir) = explicit_override {
            if !dir.as_os_str().is_empty() {
                return Self::in_dir(dir);
            }
        }

        if let Ok(env_dir) = std::env::var("VERON_DATA_DIR") {
            let trimmed = env_dir.trim();
            if !trimmed.is_empty() {
                return Self::in_dir(PathBuf::from(trimmed));
            }
        }

        if let Ok(exe) = std::env::current_exe() {
            if let Some(exe_dir) = exe.parent() {
                if exe_dir.join("veron.portable").exists() {
                    return Self::in_dir(exe_dir.join(".veron"));
                }
            }
        }

        #[cfg(target_os = "windows")]
        {
            if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
                if !local_app_data.trim().is_empty() {
                    return Self::in_dir(PathBuf::from(local_app_data).join("Veron").join("data"));
                }
            }
            if let Ok(profile) = std::env::var("USERPROFILE") {
                if !profile.trim().is_empty() {
                    return Self::in_dir(PathBuf::from(profile).join(".veron"));
                }
            }
        }

        #[cfg(target_os = "macos")]
        {
            if let Ok(home) = std::env::var("HOME") {
                if !home.trim().is_empty() {
                    return Self::in_dir(
                        PathBuf::from(home)
                            .join("Library")
                            .join("Application Support")
                            .join("Veron"),
                    );
                }
            }
        }

        #[cfg(all(unix, not(target_os = "macos")))]
        {
            if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
                if !xdg.trim().is_empty() {
                    return Self::in_dir(PathBuf::from(xdg).join("veron"));
                }
            }
            if let Ok(home) = std::env::var("HOME") {
                if !home.trim().is_empty() {
                    return Self::in_dir(
                        PathBuf::from(home)
                            .join(".local")
                            .join("share")
                            .join("veron"),
                    );
                }
            }
        }

        Self::from_cwd()
    }

    /// Detects whether Veron was installed with the NSIS installer or is running portable.
    pub fn detect_install_mode() -> InstallMode {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                if dir.join("Uninstall.exe").exists() {
                    return InstallMode::Installer;
                }
            }
        }
        InstallMode::Portable
    }

    /// Root data directory.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Per-session bearer authentication token file.
    pub fn token_file(&self) -> PathBuf {
        self.root.join("session.token")
    }

    /// Dedicated WebView2 user-data directory (kept separate from install binaries).
    pub fn webview_data_dir(&self) -> PathBuf {
        self.root.join("webview")
    }

    /// Rotating log files directory.
    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }

    /// JSONL audit log for agent PC control actions.
    pub fn control_audit_file(&self) -> PathBuf {
        self.logs_dir().join("control_audit.jsonl")
    }

    /// Isolated user-data directory for the managed Chromium/Edge agent browser.
    pub fn agent_browser_dir(&self) -> PathBuf {
        self.root.join("agent-browser")
    }

    /// Downloaded update installers / binaries staging directory.
    pub fn updates_dir(&self) -> PathBuf {
        self.root.join("updates")
    }

    /// Lifetime capture statistics (counts, compression savings, cleanup totals).
    pub fn capture_stats_file(&self) -> PathBuf {
        self.root.join("capture-stats.json")
    }

    /// Persisted session & workspace snapshot for restore after quit/reboot/update.
    pub fn session_snapshot_file(&self) -> PathBuf {
        self.root.join("session-snapshot.json")
    }

    /// Compressed scrollback cache directory for restored sessions.
    pub fn scrollback_dir(&self) -> PathBuf {
        self.root.join("scrollback")
    }

    /// The captures of the screen.
    pub fn captures(&self) -> PathBuf {
        self.root.join("captures")
    }

    /// The downloads of the built-in browser.
    pub fn downloads(&self) -> PathBuf {
        self.root.join("downloads")
    }

    /// Cached Linux `veron-bridge` / `veron-mind` binaries downloaded from GitHub Releases.
    pub fn bridge_cache(&self) -> PathBuf {
        self.root.join("cache").join("bridge")
    }

    /// The directory of the browser profiles.
    pub fn browser_profiles(&self) -> PathBuf {
        self.root.join("browser-profiles")
    }

    /// The profile of a machine.
    ///
    /// One profile per machine: the local machine included. The built-in
    /// browser and the external Chromium of the same machine share it.
    pub fn browser_profile(&self, server_id: Option<&str>) -> PathBuf {
        self.browser_profiles()
            .join(crate::browser::sanitize_profile_name(server_id))
    }

    /// The settings of the app.
    pub fn settings_file(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    /// The workspaces.
    pub fn workspaces_file(&self) -> PathBuf {
        self.root.join("workspaces.json")
    }

    /// The servers.
    pub fn servers_file(&self) -> PathBuf {
        self.root.join("servers.json")
    }

    /// The named configs registry.
    pub fn configs_file(&self) -> PathBuf {
        self.root.join("configs.json")
    }

    /// Collects legacy `.veron` candidate directories that may contain state
    /// created before canonical path resolution existed.
    fn legacy_candidates(&self) -> Vec<PathBuf> {
        let mut raw = Vec::new();

        #[cfg(target_os = "windows")]
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            let base = PathBuf::from(local_app_data).join("Veron");
            raw.push(base.join(".veron"));
            raw.push(base.join("resources").join(".veron"));
        }

        if let Ok(exe) = std::env::current_exe() {
            if let Some(exe_dir) = exe.parent() {
                raw.push(exe_dir.join(".veron"));
                raw.push(exe_dir.join("resources").join(".veron"));
            }
        }

        if let Ok(cwd) = std::env::current_dir() {
            raw.push(cwd.join(".veron"));
        }

        let self_canon = self
            .root
            .canonicalize()
            .unwrap_or_else(|_| self.root.clone());
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for p in raw {
            if !p.is_dir() {
                continue;
            }
            let canon = p.canonicalize().unwrap_or_else(|_| p.clone());
            if canon == self_canon || !seen.insert(canon) {
                continue;
            }
            out.push(p);
        }
        out
    }

    /// Performs an idempotent one-time migration from legacy `.veron` folders
    /// into this canonical data root.
    pub fn migrate_legacy_if_needed(&self) {
        let marker = self.root.join(".migrated-v1");
        if marker.exists() {
            return;
        }
        let candidates = self.legacy_candidates();
        if !candidates.is_empty() {
            self.migrate_from_dirs(&candidates);
        }
        let _ = std::fs::create_dir_all(&self.root);
        let _ = std::fs::write(&marker, "1\n");
    }

    /// Merges state from `legacy_dirs` into `self.root` without overwriting
    /// newer canonical data.
    pub fn migrate_from_dirs(&self, legacy_dirs: &[PathBuf]) {
        let _ = std::fs::create_dir_all(&self.root);

        // Sort candidates oldest -> newest so newer entries win during merge.
        let mut dirs_with_mtime: Vec<(PathBuf, std::time::SystemTime)> = legacy_dirs
            .iter()
            .filter(|d| d.is_dir())
            .map(|d| (d.clone(), newest_state_mtime(d)))
            .collect();
        dirs_with_mtime.sort_by_key(|(_, ts)| *ts);

        let ordered: Vec<PathBuf> = dirs_with_mtime.into_iter().map(|(d, _)| d).collect();
        if ordered.is_empty() {
            return;
        }

        // 1. Merge array-of-objects registries by `id` (servers, configs, workspaces).
        for filename in ["servers.json", "configs.json", "workspaces.json"] {
            let target = self.root.join(filename);
            if !target.exists() {
                if let Some(merged) = merge_json_array_by_id(&ordered, filename) {
                    if let Ok(text) = serde_json::to_string_pretty(&merged) {
                        let _ = std::fs::write(&target, text);
                        tracing::info!(
                            file = filename,
                            entries = merged.len(),
                            "Migrated legacy registry into canonical data directory"
                        );
                    }
                }
            }
        }

        // 2. Copy the newest valid settings.json if canonical doesn't have one.
        let target_settings = self.root.join("settings.json");
        if !target_settings.exists() {
            for dir in ordered.iter().rev() {
                let candidate = dir.join("settings.json");
                if let Ok(raw) = std::fs::read_to_string(&candidate) {
                    if serde_json::from_str::<serde_json::Value>(&raw).is_ok() {
                        let _ = std::fs::write(&target_settings, raw);
                        tracing::info!(
                            src = %candidate.display(),
                            "Migrated legacy settings.json into canonical data directory"
                        );
                        break;
                    }
                }
            }
        }

        // 3. Copy missing files from captures/, downloads/, cache/bridge/, browser-profiles/.
        for subdir in ["captures", "downloads", "cache", "browser-profiles"] {
            let dst_sub = self.root.join(subdir);
            for dir in &ordered {
                let src_sub = dir.join(subdir);
                if src_sub.is_dir() {
                    copy_missing_recursive(&src_sub, &dst_sub);
                }
            }
        }
    }
}

fn newest_state_mtime(dir: &Path) -> std::time::SystemTime {
    let mut best = std::time::UNIX_EPOCH;
    for name in [
        "servers.json",
        "configs.json",
        "workspaces.json",
        "settings.json",
    ] {
        if let Ok(meta) = std::fs::metadata(dir.join(name)) {
            if let Ok(modified) = meta.modified() {
                if modified > best {
                    best = modified;
                }
            }
        }
    }
    best
}

fn merge_json_array_by_id(
    dirs_oldest_first: &[PathBuf],
    filename: &str,
) -> Option<Vec<serde_json::Value>> {
    let mut by_id: Vec<(Option<String>, serde_json::Value)> = Vec::new();
    let mut found_any = false;

    for dir in dirs_oldest_first {
        let path = dir.join(filename);
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(&raw)
        else {
            continue;
        };
        found_any = true;
        for item in items {
            let id = item
                .get("id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            if let Some(ref key) = id {
                if let Some(existing) = by_id
                    .iter_mut()
                    .find(|(k, _)| k.as_deref() == Some(key.as_str()))
                {
                    existing.1 = item;
                    continue;
                }
            }
            by_id.push((id, item));
        }
    }

    if !found_any || by_id.is_empty() {
        None
    } else {
        Some(by_id.into_iter().map(|(_, v)| v).collect())
    }
}

fn copy_missing_recursive(src: &Path, dst: &Path) {
    let Ok(entries) = std::fs::read_dir(src) else {
        return;
    };
    let _ = std::fs::create_dir_all(dst);
    for entry in entries.flatten() {
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            copy_missing_recursive(&src_path, &dst_path);
        } else if src_path.is_file() && !dst_path.exists() {
            let _ = std::fs::copy(&src_path, &dst_path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_lives_in_the_root() {
        let paths = VeronPaths::in_dir("/tmp/veron");

        assert_eq!(paths.captures(), PathBuf::from("/tmp/veron/captures"));
        assert_eq!(paths.downloads(), PathBuf::from("/tmp/veron/downloads"));
        assert_eq!(
            paths.bridge_cache(),
            PathBuf::from("/tmp/veron/cache/bridge")
        );
        assert_eq!(
            paths.settings_file(),
            PathBuf::from("/tmp/veron/settings.json")
        );
        assert_eq!(
            paths.workspaces_file(),
            PathBuf::from("/tmp/veron/workspaces.json")
        );
        assert_eq!(
            paths.servers_file(),
            PathBuf::from("/tmp/veron/servers.json")
        );
        assert_eq!(
            paths.webview_data_dir(),
            PathBuf::from("/tmp/veron/webview")
        );
        assert_eq!(paths.logs_dir(), PathBuf::from("/tmp/veron/logs"));
        assert_eq!(paths.updates_dir(), PathBuf::from("/tmp/veron/updates"));
    }

    #[test]
    fn a_machine_has_one_profile() {
        let paths = VeronPaths::in_dir("/tmp/veron");

        assert_eq!(
            paths.browser_profile(None),
            PathBuf::from("/tmp/veron/browser-profiles/local")
        );
        assert_eq!(
            paths.browser_profile(Some("srv-1")),
            PathBuf::from("/tmp/veron/browser-profiles/srv-1")
        );
        assert_eq!(
            paths.browser_profile(Some("../../etc")),
            PathBuf::from("/tmp/veron/browser-profiles/etc")
        );
    }

    #[test]
    fn migrate_merges_two_legacy_directories_without_losing_entries() {
        let base = std::env::temp_dir().join(format!("veron_migrate_{}", uuid::Uuid::new_v4()));
        let legacy_a = base.join("legacy_a");
        let legacy_b = base.join("legacy_b");
        let canonical = base.join("canonical");

        std::fs::create_dir_all(legacy_a.join("captures")).unwrap();
        std::fs::create_dir_all(legacy_b.join("captures")).unwrap();

        std::fs::write(
            legacy_a.join("servers.json"),
            r#"[{"id":"srv-1","name":"Alpha","host":"1.1.1.1"}]"#,
        )
        .unwrap();
        std::fs::write(
            legacy_b.join("servers.json"),
            r#"[{"id":"srv-2","name":"Beta","host":"2.2.2.2"}]"#,
        )
        .unwrap();
        std::fs::write(
            legacy_b.join("configs.json"),
            r#"[{"id":"cfg-1","name":"Env","path":"/etc/app.env"}]"#,
        )
        .unwrap();
        std::fs::write(legacy_a.join("captures").join("a.webp"), b"img-a").unwrap();
        std::fs::write(legacy_b.join("captures").join("b.webp"), b"img-b").unwrap();

        let paths = VeronPaths::in_dir(&canonical);
        paths.migrate_from_dirs(&[legacy_a, legacy_b]);

        let servers: Vec<serde_json::Value> =
            serde_json::from_str(&std::fs::read_to_string(paths.servers_file()).unwrap()).unwrap();
        assert_eq!(servers.len(), 2);

        let configs: Vec<serde_json::Value> =
            serde_json::from_str(&std::fs::read_to_string(paths.configs_file()).unwrap()).unwrap();
        assert_eq!(configs.len(), 1);

        assert!(paths.captures().join("a.webp").exists());
        assert!(paths.captures().join("b.webp").exists());

        let _ = std::fs::remove_dir_all(base);
    }
}
