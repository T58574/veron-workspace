//! Reading and writing the files of the state.
//!
//! Two rules live here. A file that cannot be parsed is kept aside instead
//! of being replaced by a default: the default would be written back over
//! it and the file of the user would be lost without a trace. And a write is
//! atomic: the content goes into a temporary file that replaces the old
//! one, so a crash in the middle leaves the old file, never half a file.

use super::types::{default_owner_id, NamedConfig, RemoteServer, VeronSettings, Workspace};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::path::{Path, PathBuf};

/// Why a file of the state could not be read or written.
#[derive(Debug)]
pub enum StorageError {
    /// The file exists but is not the JSON that was expected.
    Corrupt { path: PathBuf, reason: String },
    /// The file could not be read or written.
    Io { path: PathBuf, reason: String },
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StorageError::Corrupt { path, reason } => {
                write!(f, "{} is not valid JSON: {}", path.display(), reason)
            }
            StorageError::Io { path, reason } => {
                write!(f, "{} could not be used: {}", path.display(), reason)
            }
        }
    }
}

impl std::error::Error for StorageError {}

/// Reads a JSON file.
///
/// A missing file is not an error: there is nothing there yet. A file that
/// is not valid JSON is one.
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, StorageError> {
    let content = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(StorageError::Io {
                path: path.to_path_buf(),
                reason: err.to_string(),
            })
        }
    };

    serde_json::from_str(&content)
        .map(Some)
        .map_err(|err| StorageError::Corrupt {
            path: path.to_path_buf(),
            reason: err.to_string(),
        })
}

/// Writes a JSON file.
///
/// The write is atomic: the content goes into a temporary file next to it
/// and that file replaces the old one.
pub fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), StorageError> {
    let json = serde_json::to_string_pretty(value).map_err(|err| StorageError::Io {
        path: path.to_path_buf(),
        reason: err.to_string(),
    })?;

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| StorageError::Io {
            path: path.to_path_buf(),
            reason: err.to_string(),
        })?;
    }

    let temp_path = path.with_extension("json.tmp");
    std::fs::write(&temp_path, json).map_err(|err| StorageError::Io {
        path: path.to_path_buf(),
        reason: err.to_string(),
    })?;

    std::fs::rename(&temp_path, path).map_err(|err| {
        let _ = std::fs::remove_file(&temp_path);
        StorageError::Io {
            path: path.to_path_buf(),
            reason: err.to_string(),
        }
    })
}

/// Keeps a broken file aside, so the user can look at it and fix it.
///
/// The file is moved, not copied: the state of the app starts from the
/// defaults, and the broken file waits next to it.
fn quarantine(path: &Path) -> Option<PathBuf> {
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let backup = path.with_extension(format!("broken-{stamp}"));
    std::fs::rename(path, &backup).ok().map(|_| backup)
}

/// Reads a JSON file, and keeps a broken one aside.
fn read_or_quarantine<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, StorageError> {
    match read_json(path) {
        Ok(value) => Ok(value),
        Err(err @ StorageError::Corrupt { .. }) => {
            let backup = quarantine(path);
            match &backup {
                Some(backup) => tracing::warn!(
                    "{} is broken and was kept as {}: {}",
                    path.display(),
                    backup.display(),
                    err
                ),
                None => tracing::warn!("{} is broken: {}", path.display(), err),
            }
            Ok(None)
        }
        Err(err) => Err(err),
    }
}

pub fn load_or_init_settings(settings_file: &Path) -> VeronSettings {
    match read_or_quarantine::<VeronSettings>(settings_file) {
        Ok(Some(settings)) => settings,
        Ok(None) => VeronSettings::default(),
        Err(err) => {
            tracing::warn!("Starting with the default settings: {}", err);
            VeronSettings::default()
        }
    }
}

pub fn load_or_init_workspaces(workspaces_file: &Path, default_cwd: &str) -> Vec<Workspace> {
    let loaded = match read_or_quarantine::<Vec<Workspace>>(workspaces_file) {
        Ok(Some(list)) if !list.is_empty() => Some(list),
        Ok(_) => None,
        Err(err) => {
            tracing::warn!("Starting with the default workspace: {}", err);
            None
        }
    };
    if let Some(list) = loaded {
        return list;
    }

    let default_workspace = Workspace {
        id: "default".to_string(),
        name: "veron".to_string(),
        path: default_cwd.to_string(),
        kind: Some("terminal".to_string()),
        branch: None,
        owner_id: default_owner_id(),
    };
    let list = vec![default_workspace];
    // The file is written only when it was missing. A broken file was kept
    // aside, and writing over it would throw away what the user had.
    if !workspaces_file.exists() {
        if let Err(err) = write_json(workspaces_file, &list) {
            tracing::warn!("The default workspace was not saved: {}", err);
        }
    }
    list
}

pub fn load_or_init_servers(servers_file: &Path) -> Vec<RemoteServer> {
    match read_or_quarantine::<Vec<RemoteServer>>(servers_file) {
        Ok(Some(mut servers)) => {
            for s in &mut servers {
                if let Some(ref mut k) = s.key_path {
                    *k = k.trim().replace('\\', "/");
                }
            }
            servers
        }
        Ok(None) => Vec::new(),
        Err(err) => {
            tracing::warn!("Starting with no servers: {}", err);
            Vec::new()
        }
    }
}

pub fn load_or_init_configs(configs_file: &Path) -> Vec<NamedConfig> {
    match read_or_quarantine::<Vec<NamedConfig>>(configs_file) {
        Ok(Some(configs)) => configs,
        Ok(None) => Vec::new(),
        Err(err) => {
            tracing::warn!("Starting with no named configs: {}", err);
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("veron_storage_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn a_file_survives_a_round_trip() {
        let dir = temp_dir();
        let path = dir.join("settings.json");

        let settings = VeronSettings {
            default_cwd: Some("/tmp/work".to_string()),
            ..Default::default()
        };
        write_json(&path, &settings).expect("write");

        let loaded: VeronSettings = read_json(&path).expect("read").expect("the file is there");
        assert_eq!(loaded.default_cwd.as_deref(), Some("/tmp/work"));

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_missing_file_is_not_an_error() {
        let dir = temp_dir();
        let path = dir.join("nothing.json");

        let loaded: Option<VeronSettings> = read_json(&path).expect("read");
        assert!(loaded.is_none());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_broken_file_is_kept_aside() {
        let dir = temp_dir();
        let path = dir.join("settings.json");
        std::fs::write(&path, "{ this is not json").expect("write");

        // The settings start from the defaults, and the broken file waits
        // next to them instead of being overwritten.
        let settings = load_or_init_settings(&path);
        assert!(settings.default_cwd.is_none());

        let kept: Vec<_> = std::fs::read_dir(&dir)
            .expect("read dir")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|name| name.starts_with("settings.broken-"))
            .collect();
        assert_eq!(kept.len(), 1, "the broken file must be kept");

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_write_leaves_no_temporary_file() {
        let dir = temp_dir();
        let path = dir.join("servers.json");

        write_json(&path, &Vec::<RemoteServer>::new()).expect("write");

        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .expect("read dir")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "a temporary file was left behind");

        let _ = std::fs::remove_dir_all(dir);
    }
}
