use crate::pty::PtyInstance;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionInfo {
    pub id: String,
    pub name: String,
    pub shell: String,
    pub cwd: String,
    pub workspace_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_id: Option<String>,
    #[serde(default = "default_owner_id")]
    pub owner_id: String,
    pub created_at: i64,
    pub is_alive: bool,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub active_process: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    /// The exit code of a session that has ended. `None` while it runs.
    ///
    /// The auto-reconnect of the client reads it to tell a dropped SSH
    /// connection (a non-zero code) from a shell the user left on purpose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
}

pub fn default_owner_id() -> String {
    "admin".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default = "default_owner_id")]
    pub owner_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveState {
    pub workspace_id: Option<String>,
    pub session_id: Option<String>,
}

pub struct Session {
    pub id: String,
    pub name: String,
    pub shell: String,
    pub cwd: String,
    pub workspace_id: String,
    pub server_id: Option<String>,
    pub owner_id: String,
    pub created_at: i64,
    /// The scrollback and the live stream of the session.
    pub output: crate::session::output::SessionOutput,
    pub pty: Arc<Mutex<PtyInstance>>,
    pub active_title: Arc<Mutex<Option<String>>>,
    pub last_exit_code: Arc<std::sync::atomic::AtomicI32>,
}

impl Session {
    pub fn to_info(&self) -> SessionInfo {
        self.to_info_with_tree(&crate::ports::ProcessTree::default())
    }

    /// Builds the public session info using an already-taken process tree.
    ///
    /// Taking the process snapshot is the expensive part, so callers that
    /// inspect several sessions pass one shared tree instead of letting each
    /// session take its own.
    pub fn to_info_with_tree(&self, tree: &crate::ports::ProcessTree) -> SessionInfo {
        let (is_alive, pid, maybe_exit_code) = {
            let mut pty = self.pty.lock();
            let exit = pty.try_wait();
            (pty.running.load(Ordering::Relaxed), pty.process_id(), exit)
        };

        if let Some(code) = maybe_exit_code {
            self.last_exit_code.store(code, Ordering::Relaxed);
        }

        let title_process = self.active_title.lock().clone();
        let child_process =
            pid.and_then(|pid| crate::ports::active_child_process_from_tree(pid, tree));
        let active_process = child_process.or(title_process);

        let exit_code = if is_alive {
            None
        } else {
            let code = self.last_exit_code.load(Ordering::Relaxed);
            // An SSH session that terminated without an explicit exit code was
            // dropped or killed abnormally. Default to 255 (OpenSSH error code).
            if self.server_id.is_some() && code == 0 && maybe_exit_code.is_none() {
                Some(255)
            } else {
                Some(code)
            }
        };

        let status = if !is_alive {
            if exit_code == Some(0) {
                Some("completed".to_string())
            } else {
                Some("failed".to_string())
            }
        } else if active_process.is_some() {
            Some("busy".to_string())
        } else {
            Some("idle".to_string())
        };

        SessionInfo {
            id: self.id.clone(),
            name: self.name.clone(),
            shell: self.shell.clone(),
            cwd: self.cwd.clone(),
            workspace_id: self.workspace_id.clone(),
            server_id: self.server_id.clone(),
            owner_id: self.owner_id.clone(),
            created_at: self.created_at,
            is_alive,
            pid,
            active_process,
            status,
            exit_code,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct VeronSettings {
    #[serde(default)]
    pub default_cwd: Option<String>,
    #[serde(default)]
    pub theme_id: Option<String>,
    #[serde(default)]
    pub theme_mode: Option<String>,
    #[serde(default)]
    pub custom_accent: Option<String>,
    #[serde(default)]
    pub reverse_tunnel_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteServer {
    pub id: String,
    pub name: String,
    pub host: String,
    #[serde(default = "default_ssh_port")]
    pub port: u16,
    #[serde(default = "default_ssh_user")]
    pub user: String,
    #[serde(default)]
    pub key_path: Option<String>,
    #[serde(default)]
    pub default_cwd: Option<String>,
    #[serde(default = "default_true")]
    pub reverse_tunnel: bool,
    #[serde(default)]
    pub reverse_port: Option<u16>,
    #[serde(default)]
    pub forward_ports: Vec<u16>,
    #[serde(default)]
    pub init_cmd: Option<String>,
}

pub fn default_ssh_port() -> u16 {
    22
}

pub fn default_ssh_user() -> String {
    "root".to_string()
}

pub fn default_true() -> bool {
    true
}

pub fn default_config_format() -> String {
    "auto".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NamedConfig {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_id: Option<String>,
    pub path: String,
    #[serde(default = "default_config_format")]
    pub format: String,
    #[serde(default)]
    pub is_secret: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restart_service: Option<String>,
    #[serde(default = "default_true")]
    pub restart_user_unit: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}
