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
    /// Last command that was running in this pane before snapshot restore (for 1-click re-run).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restored_command: Option<String>,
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
    /// Live working directory updated from OSC 7 / OSC 9;9 sequences.
    pub live_cwd: Arc<Mutex<String>>,
    pub workspace_id: String,
    pub server_id: Option<String>,
    pub owner_id: String,
    pub created_at: i64,
    /// The scrollback and the live stream of the session.
    pub output: crate::session::output::SessionOutput,
    pub pty: Arc<Mutex<PtyInstance>>,
    pub active_title: Arc<Mutex<Option<String>>>,
    pub last_exit_code: Arc<std::sync::atomic::AtomicI32>,
    /// Optional command suggested for 1-click re-run after session snapshot restore.
    pub restored_command: Arc<Mutex<Option<String>>>,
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

        let current_cwd = {
            let live = self.live_cwd.lock();
            if live.trim().is_empty() {
                self.cwd.clone()
            } else {
                live.clone()
            }
        };
        let restored_command = self.restored_command.lock().clone();

        SessionInfo {
            id: self.id.clone(),
            name: self.name.clone(),
            shell: self.shell.clone(),
            cwd: current_cwd,
            workspace_id: self.workspace_id.clone(),
            server_id: self.server_id.clone(),
            owner_id: self.owner_id.clone(),
            created_at: self.created_at,
            is_alive,
            pid,
            active_process,
            status,
            exit_code,
            restored_command,
        }
    }
}

pub fn default_capture_ttl_hours() -> u64 {
    24
}

pub fn default_control_mode() -> String {
    "off".to_string()
}

pub fn default_control_kill_hotkey() -> Option<String> {
    Some("Ctrl+Shift+Pause".to_string())
}

pub fn default_control_screenshot_max_width() -> u32 {
    1600
}

pub fn default_control_screenshot_quality() -> u8 {
    80
}

pub fn default_voice_hotkey() -> Option<String> {
    Some("RightCtrl".to_string())
}

pub fn default_voice_language() -> String {
    "ru,en".to_string()
}

pub fn default_voice_model_pack() -> String {
    "en-ru-uk".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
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
    /// Auto-cleanup TTL for local and remote captures in hours (0 = disabled, default = 24h).
    #[serde(default = "default_capture_ttl_hours")]
    pub capture_ttl_hours: u64,
    /// Automatically clean expired screenshots on configured remote SSH servers.
    #[serde(default = "default_true")]
    pub capture_auto_clean_remote: bool,
    /// Run core PTY/HTTP server as a detached daemon so closing the GUI keeps terminals alive.
    #[serde(default = "default_true")]
    pub daemon_mode_enabled: bool,
    /// Save & restore workspaces, panes, live CWDs, and scrollback across full restarts/reboots.
    #[serde(default = "default_true")]
    pub restore_sessions_on_startup: bool,
    /// Automatically check GitHub Releases for new Veron versions.
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    /// Agent PC control master mode: "off", "observe", or "full".
    #[serde(default = "default_control_mode")]
    pub control_mode: String,
    /// Allow screenshot capture and monitor enumeration when control_mode != "off".
    #[serde(default)]
    pub control_screen_enabled: bool,
    /// Allow mouse/keyboard input and window focus when control_mode == "full".
    #[serde(default)]
    pub control_input_enabled: bool,
    /// Allow launching and proxying CDP for the dedicated agent browser when control_mode != "off".
    #[serde(default)]
    pub control_browser_enabled: bool,
    /// Global emergency kill-switch hotkey (e.g. "Ctrl+Shift+Pause").
    #[serde(default = "default_control_kill_hotkey")]
    pub control_kill_hotkey: Option<String>,
    /// Optional explicit executable path for a Chromium-based browser.
    #[serde(default)]
    pub control_browser_path: Option<String>,
    /// Optional fixed local loopback CDP port for the managed browser (None = ephemeral).
    #[serde(default)]
    pub control_browser_cdp_port: Option<u16>,
    /// Maximum width in pixels for control screenshots (640..=3840).
    #[serde(default = "default_control_screenshot_max_width")]
    pub control_screenshot_max_width: u32,
    /// JPEG quality for control screenshots (30..=95).
    #[serde(default = "default_control_screenshot_quality")]
    pub control_screenshot_quality: u8,
    /// Show native click-through on-screen agent activity indicator while Agent Control is acting.
    #[serde(default = "default_true")]
    pub control_overlay_enabled: bool,
    /// Enable local real-time voice transcription via TinyASR.
    #[serde(default)]
    pub voice_enabled: bool,
    /// Global push-to-talk hotkey for voice dictation (e.g. "RightCtrl", "F8", "Ctrl+Space").
    #[serde(default = "default_voice_hotkey")]
    pub voice_hotkey: Option<String>,
    /// Target dictation languages (comma-separated codes like "ru,en", "ru", "en", or "auto").
    #[serde(default = "default_voice_language")]
    pub voice_language: String,
    /// TinyASR model pack name downloaded from HuggingFace.
    #[serde(default = "default_voice_model_pack")]
    pub voice_model_pack: String,
    /// Optional explicit microphone input device name (None = system default).
    #[serde(default)]
    pub voice_device: Option<String>,
    /// Show native on-screen indicator pill while recording voice input.
    #[serde(default = "default_true")]
    pub voice_overlay_enabled: bool,
}

impl Default for VeronSettings {
    fn default() -> Self {
        Self {
            default_cwd: None,
            theme_id: None,
            theme_mode: None,
            custom_accent: None,
            reverse_tunnel_enabled: false,
            capture_ttl_hours: default_capture_ttl_hours(),
            capture_auto_clean_remote: true,
            daemon_mode_enabled: true,
            restore_sessions_on_startup: true,
            auto_check_updates: true,
            control_mode: default_control_mode(),
            control_screen_enabled: false,
            control_input_enabled: false,
            control_browser_enabled: false,
            control_kill_hotkey: default_control_kill_hotkey(),
            control_browser_path: None,
            control_browser_cdp_port: None,
            control_screenshot_max_width: default_control_screenshot_max_width(),
            control_screenshot_quality: default_control_screenshot_quality(),
            control_overlay_enabled: true,
            voice_enabled: false,
            voice_hotkey: default_voice_hotkey(),
            voice_language: default_voice_language(),
            voice_model_pack: default_voice_model_pack(),
            voice_device: None,
            voice_overlay_enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct CaptureDailyStat {
    pub date: String,
    pub sent: u64,
    pub saved_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct CaptureStats {
    pub total_sent: u64,
    pub total_remote_sent: u64,
    pub total_original_bytes: u64,
    pub total_optimized_bytes: u64,
    pub total_saved_bytes: u64,
    pub local_cleaned_count: u64,
    pub local_cleaned_bytes: u64,
    pub remote_cleaned_count: u64,
    pub remote_cleaned_bytes: u64,
    #[serde(default)]
    pub last_cleanup_ts: Option<i64>,
    #[serde(default)]
    pub daily: Vec<CaptureDailyStat>,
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
