//! Encrypted session & scrollback snapshot persistence.
//!
//! Saves open terminal panes (name, shell, live CWD, workspace, SSH server,
//! last active command, and gzipped + encrypted scrollback tail) so that even
//! after a full quit, app update, or OS reboot, Veron restores your windows
//! without forcing you to re-open panes and hunt down directories manually.

use super::manager::SessionManager;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};

const MAX_SNAPSHOT_SCROLLBACK_BYTES: usize = 128 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedSessionEntry {
    pub id: String,
    pub name: String,
    pub shell: String,
    pub cwd: String,
    pub workspace_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_id: Option<String>,
    #[serde(default)]
    pub owner_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_command: Option<String>,
    #[serde(default)]
    pub rows: u16,
    #[serde(default)]
    pub cols: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SessionSnapshot {
    pub saved_at: i64,
    pub active_workspace_id: Option<String>,
    pub active_session_id: Option<String>,
    pub sessions: Vec<SavedSessionEntry>,
}

impl SessionManager {
    /// Captures all currently open sessions (including live CWD, active process,
    /// and compressed encrypted scrollback tails) into the canonical data dir.
    pub fn save_session_snapshot(&self) -> Result<usize, String> {
        let sessions_list = self.list_sessions();
        let active = self.get_active_state();
        let scrollback_dir = self.paths.scrollback_dir();
        let _ = std::fs::create_dir_all(&scrollback_dir);
        let _ = crate::win_platform::restrict_path_to_current_user(&scrollback_dir);

        let mut entries = Vec::with_capacity(sessions_list.len());
        let mut active_ids = std::collections::HashSet::new();

        for info in sessions_list {
            let (rows, cols, raw_scrollback) = if let Some(sess) = self.get_session(&info.id) {
                let pty = sess.pty.lock();
                (pty.rows, pty.cols, sess.output.raw())
            } else {
                (24, 80, Vec::new())
            };

            if !raw_scrollback.is_empty() {
                let tail_start = raw_scrollback
                    .len()
                    .saturating_sub(MAX_SNAPSHOT_SCROLLBACK_BYTES);
                let tail = &raw_scrollback[tail_start..];
                if let Ok(compressed) = gzip_bytes(tail) {
                    if let Ok(encrypted) = self.vault.encrypt(&compressed) {
                        let sb_path = scrollback_dir.join(format!("{}.vsb", info.id));
                        let _ = crate::crypto::write_secret_file(&sb_path, &encrypted);
                    }
                }
            }

            active_ids.insert(info.id.clone());
            entries.push(SavedSessionEntry {
                id: info.id,
                name: info.name,
                shell: info.shell,
                cwd: info.cwd,
                workspace_id: info.workspace_id,
                server_id: info.server_id,
                owner_id: info.owner_id,
                last_command: info.active_process.or(info.restored_command),
                rows,
                cols,
            });
        }

        // Prune orphaned scrollback files from closed sessions.
        if let Ok(dir_entries) = std::fs::read_dir(&scrollback_dir) {
            for entry in dir_entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if let Some(stem) = name.strip_suffix(".vsb") {
                    if !active_ids.contains(stem) {
                        let _ = std::fs::remove_file(entry.path());
                    }
                }
            }
        }

        let count = entries.len();
        let snapshot = SessionSnapshot {
            saved_at: chrono::Utc::now().timestamp(),
            active_workspace_id: active.workspace_id,
            active_session_id: active.session_id,
            sessions: entries,
        };

        super::storage::write_json_encrypted(
            &self.paths.session_snapshot_file(),
            &snapshot,
            &self.vault,
        )
        .map_err(|e| e.to_string())?;

        Ok(count)
    }

    /// Restores sessions from the last encrypted snapshot if enabled.
    /// Returns the number of restored sessions.
    pub fn restore_session_snapshot(&self, local_port: u16, auth_token: Option<&str>) -> usize {
        if !self.get_settings().restore_sessions_on_startup {
            return 0;
        }
        let snapshot = match super::storage::read_json_encrypted::<SessionSnapshot>(
            &self.paths.session_snapshot_file(),
            &self.vault,
        ) {
            Ok(Some(snap)) if !snap.sessions.is_empty() => snap,
            _ => return 0,
        };

        let scrollback_dir = self.paths.scrollback_dir();
        let mut restored = 0usize;

        for entry in snapshot.sessions {
            // Re-build SSH command cleanly if this was a remote server session.
            let shell_cmd = if let Some(ref srv_id) = entry.server_id {
                if let Some(server) = self.get_server(srv_id) {
                    let remote_reverse_port = if server.reverse_tunnel {
                        Some(server.reverse_port.unwrap_or(crate::server::DEFAULT_PORT))
                    } else {
                        None
                    };
                    self.build_ssh_command_for_session(
                        &server,
                        None,
                        Some(local_port),
                        auth_token,
                        remote_reverse_port,
                    )
                } else {
                    continue;
                }
            } else {
                entry.shell.clone()
            };

            let valid_cwd =
                if entry.server_id.is_none() && std::path::Path::new(&entry.cwd).is_dir() {
                    Some(entry.cwd.clone())
                } else {
                    None
                };

            let rows = if entry.rows >= 5 { entry.rows } else { 24 };
            let cols = if entry.cols >= 10 { entry.cols } else { 80 };

            let saved_scrollback = load_scrollback(
                &scrollback_dir.join(format!("{}.vsb", entry.id)),
                &self.vault,
            );

            match self.create_session_with_restore(
                Some(entry.id.clone()),
                Some(shell_cmd),
                valid_cwd,
                Some(entry.name),
                Some(entry.workspace_id),
                None,
                entry.server_id,
                if entry.owner_id.is_empty() {
                    None
                } else {
                    Some(entry.owner_id)
                },
                rows,
                cols,
                saved_scrollback,
                entry.last_command,
            ) {
                Ok(_) => restored += 1,
                Err(err) => {
                    tracing::warn!("Failed to restore session {}: {}", entry.id, err);
                }
            }
        }

        if restored > 0 {
            self.set_active_state(snapshot.active_workspace_id, snapshot.active_session_id);
            tracing::info!("Restored {} session(s) from encrypted snapshot", restored);
        }

        restored
    }
}

fn gzip_bytes(data: &[u8]) -> Result<Vec<u8>, std::io::Error> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::fast());
    enc.write_all(data)?;
    enc.finish()
}

fn gunzip_bytes(data: &[u8]) -> Result<Vec<u8>, std::io::Error> {
    let mut dec = GzDecoder::new(data);
    let mut out = Vec::new();
    dec.read_to_end(&mut out)?;
    Ok(out)
}

fn load_scrollback(path: &std::path::Path, vault: &crate::crypto::StateVault) -> Option<Vec<u8>> {
    let raw = std::fs::read(path).ok()?;
    let (compressed, _) = vault.decrypt_or_plaintext(&raw).ok()?;
    let bytes = gunzip_bytes(&compressed).ok()?;
    if bytes.is_empty() {
        None
    } else {
        Some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gzip_round_trip() {
        let sample = b"line 1\r\nline 2\r\nhello veron\r\n";
        let gz = gzip_bytes(sample).unwrap();
        let out = gunzip_bytes(&gz).unwrap();
        assert_eq!(out, sample);
    }
}
