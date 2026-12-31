//! Reading and writing the files of the state.
//!
//! Three rules live here:
//! 1. State files are encrypted transparently at rest (`VRN1` AES-256-GCM
//!    envelope backed by `StateVault` + owner-only ACLs). Legacy plaintext JSON
//!    is read cleanly and automatically upgraded on write.
//! 2. A file that cannot be parsed is kept aside instead of being replaced by a
//!    default: the default would overwrite it and user data would be lost.
//! 3. Every write is atomic: bytes go into a temporary file next to the target
//!    and replace it via rename, so a crash never leaves half a file.

use super::types::{default_owner_id, NamedConfig, RemoteServer, VeronSettings, Workspace};
use crate::crypto::StateVault;
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::path::{Path, PathBuf};

/// Why a file of the state could not be read or written.
#[derive(Debug)]
pub enum StorageError {
    /// The file exists but is not valid JSON or could not be decrypted.
    Corrupt { path: PathBuf, reason: String },
    /// The file could not be read or written.
    Io { path: PathBuf, reason: String },
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StorageError::Corrupt { path, reason } => {
                write!(f, "{} is corrupt or unreadable: {}", path.display(), reason)
            }
            StorageError::Io { path, reason } => {
                write!(f, "{} could not be used: {}", path.display(), reason)
            }
        }
    }
}

impl std::error::Error for StorageError {}

/// Reads a JSON file (plaintext).
#[allow(dead_code)]
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, StorageError> {
    read_json_inner(path, None)
}

/// Reads a JSON file transparently decrypting `VRN1` envelopes when `vault` is provided.
/// If a legacy plaintext file is read with a vault present, it is transparently
/// re-saved in encrypted format so secrets do not stay plaintext on disk.
pub fn read_json_encrypted<T: DeserializeOwned + Serialize>(
    path: &Path,
    vault: &StateVault,
) -> Result<Option<T>, StorageError> {
    let raw = match std::fs::read(path) {
        Ok(b) => b,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(StorageError::Io {
                path: path.to_path_buf(),
                reason: err.to_string(),
            })
        }
    };

    let (plaintext, was_encrypted) =
        vault
            .decrypt_or_plaintext(&raw)
            .map_err(|reason| StorageError::Corrupt {
                path: path.to_path_buf(),
                reason,
            })?;

    let value: T = serde_json::from_slice(&plaintext).map_err(|err| StorageError::Corrupt {
        path: path.to_path_buf(),
        reason: err.to_string(),
    })?;

    if !was_encrypted {
        if let Err(err) = write_json_encrypted(path, &value, vault) {
            tracing::warn!(
                "Failed to upgrade {} to encrypted storage: {}",
                path.display(),
                err
            );
        }
    }

    Ok(Some(value))
}

fn read_json_inner<T: DeserializeOwned>(
    path: &Path,
    vault: Option<&StateVault>,
) -> Result<Option<T>, StorageError> {
    let raw = match std::fs::read(path) {
        Ok(b) => b,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(StorageError::Io {
                path: path.to_path_buf(),
                reason: err.to_string(),
            })
        }
    };

    let plaintext = match vault {
        Some(v) => {
            v.decrypt_or_plaintext(&raw)
                .map_err(|reason| StorageError::Corrupt {
                    path: path.to_path_buf(),
                    reason,
                })?
                .0
        }
        None => raw,
    };

    serde_json::from_slice(&plaintext)
        .map(Some)
        .map_err(|err| StorageError::Corrupt {
            path: path.to_path_buf(),
            reason: err.to_string(),
        })
}

/// Writes a plaintext JSON file atomically.
#[allow(dead_code)]
pub fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), StorageError> {
    let json = serde_json::to_vec_pretty(value).map_err(|err| StorageError::Io {
        path: path.to_path_buf(),
        reason: err.to_string(),
    })?;
    write_atomic_bytes(path, &json)
}

/// Writes an encrypted `VRN1` JSON file atomically with owner-only ACLs.
pub fn write_json_encrypted<T: Serialize>(
    path: &Path,
    value: &T,
    vault: &StateVault,
) -> Result<(), StorageError> {
    let json = serde_json::to_vec_pretty(value).map_err(|err| StorageError::Io {
        path: path.to_path_buf(),
        reason: err.to_string(),
    })?;
    let encrypted = vault.encrypt(&json).map_err(|reason| StorageError::Io {
        path: path.to_path_buf(),
        reason,
    })?;
    write_atomic_bytes(path, &encrypted)
}

fn write_atomic_bytes(path: &Path, data: &[u8]) -> Result<(), StorageError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| StorageError::Io {
            path: path.to_path_buf(),
            reason: err.to_string(),
        })?;
        let _ = crate::win_platform::restrict_path_to_current_user(parent);
    }

    let temp_path = PathBuf::from(format!(
        "{}.{}.tmp",
        path.display(),
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::write(&temp_path, data).map_err(|err| StorageError::Io {
        path: path.to_path_buf(),
        reason: err.to_string(),
    })?;
    let _ = crate::win_platform::restrict_path_to_current_user(&temp_path);

    std::fs::rename(&temp_path, path).map_err(|err| {
        let _ = std::fs::remove_file(&temp_path);
        StorageError::Io {
            path: path.to_path_buf(),
            reason: err.to_string(),
        }
    })?;
    let _ = crate::win_platform::restrict_path_to_current_user(path);
    Ok(())
}

/// Keeps a broken file aside, so the user can look at it and fix it.
fn quarantine(path: &Path) -> Option<PathBuf> {
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let backup = path.with_extension(format!("broken-{stamp}"));
    std::fs::rename(path, &backup).ok().map(|_| backup)
}

/// Reads an encrypted/legacy JSON file, keeping a broken one aside.
fn read_or_quarantine<T: DeserializeOwned + Serialize>(
    path: &Path,
    vault: &StateVault,
) -> Result<Option<T>, StorageError> {
    match read_json_encrypted(path, vault) {
        Ok(value) => Ok(value),
        Err(err @ StorageError::Corrupt { .. }) => {
            let is_encrypted = std::fs::read(path)
                .map(|b| StateVault::is_encrypted(&b))
                .unwrap_or(false);
            if vault.is_ephemeral() && is_encrypted {
                tracing::warn!(
                    "{} could not be decrypted with ephemeral fallback vault (leaving file untouched): {}",
                    path.display(),
                    err
                );
                return Ok(None);
            }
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

pub fn load_or_init_settings(settings_file: &Path, vault: &StateVault) -> VeronSettings {
    match read_or_quarantine::<VeronSettings>(settings_file, vault) {
        Ok(Some(settings)) => settings,
        Ok(None) => VeronSettings::default(),
        Err(err) => {
            tracing::warn!("Starting with the default settings: {}", err);
            VeronSettings::default()
        }
    }
}

pub fn load_or_init_workspaces(
    workspaces_file: &Path,
    default_cwd: &str,
    vault: &StateVault,
) -> Vec<Workspace> {
    let loaded = match read_or_quarantine::<Vec<Workspace>>(workspaces_file, vault) {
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
    if !workspaces_file.exists() {
        if let Err(err) = write_json_encrypted(workspaces_file, &list, vault) {
            tracing::warn!("The default workspace was not saved: {}", err);
        }
    }
    list
}

pub fn load_or_init_servers(servers_file: &Path, vault: &StateVault) -> Vec<RemoteServer> {
    match read_or_quarantine::<Vec<RemoteServer>>(servers_file, vault) {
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

pub fn load_or_init_configs(configs_file: &Path, vault: &StateVault) -> Vec<NamedConfig> {
    match read_or_quarantine::<Vec<NamedConfig>>(configs_file, vault) {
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
    fn a_file_survives_an_encrypted_round_trip() {
        let dir = temp_dir();
        let path = dir.join("settings.json");
        let vault = StateVault::ephemeral();

        let settings = VeronSettings {
            default_cwd: Some("/tmp/work".to_string()),
            ..Default::default()
        };
        write_json_encrypted(&path, &settings, &vault).expect("write");

        let raw = std::fs::read(&path).expect("raw read");
        assert!(
            StateVault::is_encrypted(&raw),
            "file on disk must be encrypted"
        );

        let loaded: VeronSettings = read_json_encrypted(&path, &vault)
            .expect("read")
            .expect("the file is there");
        assert_eq!(loaded.default_cwd.as_deref(), Some("/tmp/work"));

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn legacy_plaintext_file_is_transparently_upgraded() {
        let dir = temp_dir();
        let path = dir.join("settings.json");
        let vault = StateVault::ephemeral();

        std::fs::write(&path, r#"{"default_cwd":"/tmp/legacy"}"#).expect("write legacy");
        let loaded = load_or_init_settings(&path, &vault);
        assert_eq!(loaded.default_cwd.as_deref(), Some("/tmp/legacy"));

        let raw = std::fs::read(&path).expect("raw read after upgrade");
        assert!(
            StateVault::is_encrypted(&raw),
            "legacy file should be upgraded to VRN1"
        );

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_missing_file_is_not_an_error() {
        let dir = temp_dir();
        let path = dir.join("nothing.json");
        let vault = StateVault::ephemeral();

        let loaded: Option<VeronSettings> = read_json_encrypted(&path, &vault).expect("read");
        assert!(loaded.is_none());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_broken_file_is_kept_aside() {
        let dir = temp_dir();
        let path = dir.join("settings.json");
        let vault = StateVault::ephemeral();
        std::fs::write(&path, "{ this is not json").expect("write");

        let settings = load_or_init_settings(&path, &vault);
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
        let vault = StateVault::ephemeral();

        write_json_encrypted(&path, &Vec::<RemoteServer>::new(), &vault).expect("write");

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
