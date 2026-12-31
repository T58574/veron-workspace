//! Agent PC Control subsystem: screen capture, window management, SendInput,
//! global emergency kill-switch, JSONL audit log, and managed Chromium CDP.

pub mod batch;
pub mod browser_cdp;
pub mod input;
pub mod ocr;
pub mod overlay;
pub mod screen;
pub mod sense;
pub mod uia;
pub mod vision;
pub mod window_ops;

use crate::session::SessionManager;
use chrono::Utc;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use tokio::sync::watch;

const MAX_AUDIT_BYTES: u64 = 1024 * 1024;
const MAX_AUDIT_MEMORY_ENTRIES: usize = 200;
const ACTIVE_WINDOW_MS: i64 = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ControlMode {
    Off,
    Observe,
    Full,
}

impl ControlMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "observe" | "read" | "readonly" => Self::Observe,
            "full" | "control" => Self::Full,
            _ => Self::Off,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Observe => "observe",
            Self::Full => "full",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub id: String,
    pub name: String,
    pub is_primary: bool,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale_factor: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureMeta {
    pub monitor_id: String,
    pub origin_x: i32,
    pub origin_y: i32,
    pub source_width: u32,
    pub source_height: u32,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_window: Option<String>,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowInfo {
    pub hwnd: i64,
    pub title: String,
    pub process_name: String,
    pub pid: u32,
    pub rect: WindowRect,
    pub is_foreground: bool,
    pub is_minimized: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedBrowser {
    pub kind: String,
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserDiscovery {
    pub detected: Vec<DetectedBrowser>,
    pub firefox_found: bool,
    pub selected: Option<DetectedBrowser>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserRuntimeStatus {
    pub running: bool,
    pub pid: Option<u32>,
    pub cdp_port: Option<u16>,
    pub executable: Option<String>,
    pub profile_dir: String,
    pub browser_version: Option<String>,
    pub discovery: BrowserDiscovery,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlAuditEntry {
    pub ts_ms: i64,
    pub action: String,
    pub allowed: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlStatusDto {
    pub platform_supported: bool,
    pub mode: ControlMode,
    pub screen_enabled: bool,
    pub input_enabled: bool,
    pub browser_enabled: bool,
    pub can_screen: bool,
    pub can_input: bool,
    pub can_browser: bool,
    pub kill_hotkey: Option<String>,
    pub kill_hotkey_registered: bool,
    pub kill_hotkey_error: Option<String>,
    pub screenshot_max_width: u32,
    pub screenshot_quality: u8,
    pub overlay_enabled: bool,
    pub browser_path: Option<String>,
    pub browser_cdp_port: Option<u16>,
    pub is_active_recently: bool,
    pub last_action_ts: Option<i64>,
    pub last_capture: Option<CaptureMeta>,
    pub browser: BrowserRuntimeStatus,
}

pub struct ManagedBrowser {
    pub pid: u32,
    pub port: u16,
    pub executable: String,
    pub profile_dir: String,
    pub child: Option<std::process::Child>,
}

pub struct ControlManager {
    manager: Arc<SessionManager>,
    last_capture: Mutex<Option<CaptureMeta>>,
    last_action_ts: AtomicI64,
    kill_tx: watch::Sender<u64>,
    hotkey_tx: watch::Sender<Option<String>>,
    hotkey_status: Mutex<(bool, Option<String>)>,
    hotkey_started: Mutex<bool>,
    pub(crate) browser_proc: Mutex<Option<ManagedBrowser>>,
    audit_lock: Mutex<()>,
    audit_ring: Mutex<VecDeque<ControlAuditEntry>>,
    audit_path: PathBuf,
}

impl ControlManager {
    pub fn new(manager: Arc<SessionManager>) -> Arc<Self> {
        let initial_settings = manager.get_settings();
        let initial_hotkey = initial_settings.control_kill_hotkey;
        overlay::set_enabled(initial_settings.control_overlay_enabled);
        let audit_path = manager.paths().control_audit_file();
        let (kill_tx, _) = watch::channel(0u64);
        let (hotkey_tx, _) = watch::channel(initial_hotkey);
        let existing_audit = load_audit_tail(&audit_path, MAX_AUDIT_MEMORY_ENTRIES);

        Arc::new(Self {
            manager,
            last_capture: Mutex::new(None),
            last_action_ts: AtomicI64::new(0),
            kill_tx,
            hotkey_tx,
            hotkey_status: Mutex::new((false, None)),
            hotkey_started: Mutex::new(false),
            browser_proc: Mutex::new(None),
            audit_lock: Mutex::new(()),
            audit_ring: Mutex::new(existing_audit),
            audit_path,
        })
    }

    pub fn session_manager(&self) -> &Arc<SessionManager> {
        &self.manager
    }

    pub fn mode(&self) -> ControlMode {
        ControlMode::parse(&self.manager.get_settings().control_mode)
    }

    pub fn can_screen(&self) -> bool {
        let s = self.manager.get_settings();
        ControlMode::parse(&s.control_mode) != ControlMode::Off && s.control_screen_enabled
    }

    pub fn can_input(&self) -> bool {
        let s = self.manager.get_settings();
        ControlMode::parse(&s.control_mode) == ControlMode::Full && s.control_input_enabled
    }

    pub fn can_browser(&self) -> bool {
        let s = self.manager.get_settings();
        ControlMode::parse(&s.control_mode) != ControlMode::Off && s.control_browser_enabled
    }

    pub fn ensure_screen_allowed(&self) -> Result<(), String> {
        if self.can_screen() {
            Ok(())
        } else {
            self.record_audit("screen", false, "blocked by settings");
            Err("Screen capture is disabled. Enable Agent Control (Observe or Full) and Screen Capture in Veron Settings.".to_string())
        }
    }

    pub fn ensure_input_allowed(&self) -> Result<(), String> {
        if self.can_input() {
            Ok(())
        } else {
            self.record_audit("input", false, "blocked by settings");
            Err("Mouse & keyboard control is disabled. Enable Full control mode and Mouse & Keyboard in Veron Settings.".to_string())
        }
    }

    pub fn ensure_browser_allowed(&self) -> Result<(), String> {
        if self.can_browser() {
            Ok(())
        } else {
            self.record_audit("browser", false, "blocked by settings");
            Err("Agent browser control is disabled. Enable Agent Control and Browser (CDP) in Veron Settings.".to_string())
        }
    }

    pub fn subscribe_kill(&self) -> watch::Receiver<u64> {
        self.kill_tx.subscribe()
    }

    pub fn subscribe_hotkey(&self) -> watch::Receiver<Option<String>> {
        self.hotkey_tx.subscribe()
    }

    pub fn notify_hotkey_changed(&self, hotkey: Option<String>) {
        let _ = self.hotkey_tx.send(hotkey);
    }

    pub fn set_hotkey_status(&self, registered: bool, error: Option<String>) {
        *self.hotkey_status.lock() = (registered, error);
    }

    pub fn start_hotkey_listener(self: &Arc<Self>) {
        let mut started = self.hotkey_started.lock();
        if *started {
            return;
        }
        *started = true;
        drop(started);
        input::spawn_hotkey_thread(Arc::clone(self));
    }

    /// Immediately disarms all control capabilities, aborts active CDP WebSockets
    /// and key holds, and releases any potentially stuck modifier/mouse inputs.
    pub fn trigger_kill_switch(&self, source: &str) {
        let mut settings = self.manager.get_settings();
        settings.control_mode = ControlMode::Off.as_str().to_string();
        settings.control_input_enabled = false;
        settings.control_screen_enabled = false;
        settings.control_browser_enabled = false;
        self.manager.update_settings(settings);

        let next = self.kill_tx.borrow().wrapping_add(1);
        let _ = self.kill_tx.send(next);
        overlay::set_off();
        input::release_all_inputs();
        self.record_audit("kill_switch", true, source);
        tracing::warn!(source = %source, generation = next, "Agent control kill-switch activated");
    }

    pub fn record_last_capture(&self, meta: CaptureMeta) {
        self.last_action_ts
            .store(meta.timestamp_ms, Ordering::Relaxed);
        *self.last_capture.lock() = Some(meta);
    }

    pub fn last_capture(&self) -> Option<CaptureMeta> {
        self.last_capture.lock().clone()
    }

    pub fn mark_action(&self) {
        self.last_action_ts
            .store(Utc::now().timestamp_millis(), Ordering::Relaxed);
    }

    pub fn record_audit(&self, action: &str, allowed: bool, detail: &str) {
        let ts_ms = Utc::now().timestamp_millis();
        if allowed {
            self.last_action_ts.store(ts_ms, Ordering::Relaxed);
            if !matches!(
                action,
                "kill_switch" | "settings_update" | "release_all" | "browser_stop"
            ) {
                let settings = self.manager.get_settings();
                if settings.control_overlay_enabled {
                    let is_full = ControlMode::parse(&settings.control_mode) == ControlMode::Full;
                    let (kind, label) = overlay::classify_agent_action(action, is_full);
                    overlay::pulse_agent(kind, overlay::DEFAULT_ACTIVE_TTL_MS, Some(label));
                }
            }
        }
        let entry = ControlAuditEntry {
            ts_ms,
            action: action.chars().take(64).collect(),
            allowed,
            detail: detail.chars().take(240).collect(),
        };

        {
            let mut ring = self.audit_ring.lock();
            ring.push_back(entry.clone());
            while ring.len() > MAX_AUDIT_MEMORY_ENTRIES {
                ring.pop_front();
            }
        }

        let _guard = self.audit_lock.lock();
        if let Some(parent) = self.audit_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(meta) = fs::metadata(&self.audit_path) {
            if meta.len() >= MAX_AUDIT_BYTES {
                let backup = self.audit_path.with_extension("jsonl.1");
                let _ = fs::remove_file(&backup);
                let _ = fs::rename(&self.audit_path, &backup);
            }
        }
        if let Ok(line) = serde_json::to_string(&entry) {
            if let Ok(mut file) = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.audit_path)
            {
                let _ = writeln!(file, "{}", line);
            }
        }
    }

    pub fn get_audit(&self, limit: usize) -> Vec<ControlAuditEntry> {
        let capped = limit.clamp(1, MAX_AUDIT_MEMORY_ENTRIES);
        let ring = self.audit_ring.lock();
        ring.iter().rev().take(capped).cloned().collect()
    }

    pub fn clear_audit(&self) {
        self.audit_ring.lock().clear();
        let _guard = self.audit_lock.lock();
        let _ = fs::remove_file(&self.audit_path);
        let _ = fs::remove_file(self.audit_path.with_extension("jsonl.1"));
    }

    pub async fn status(&self) -> ControlStatusDto {
        let s = self.manager.get_settings();
        let mode = ControlMode::parse(&s.control_mode);
        let (hk_ok, hk_err) = self.hotkey_status.lock().clone();
        let last_ts = self.last_action_ts.load(Ordering::Relaxed);
        let now_ms = Utc::now().timestamp_millis();
        let is_active_recently = last_ts > 0 && (now_ms - last_ts) <= ACTIVE_WINDOW_MS;
        let browser = browser_cdp::get_browser_status(self).await;

        ControlStatusDto {
            platform_supported: cfg!(windows),
            mode,
            screen_enabled: s.control_screen_enabled,
            input_enabled: s.control_input_enabled,
            browser_enabled: s.control_browser_enabled,
            can_screen: mode != ControlMode::Off && s.control_screen_enabled,
            can_input: mode == ControlMode::Full && s.control_input_enabled,
            can_browser: mode != ControlMode::Off && s.control_browser_enabled,
            kill_hotkey: s.control_kill_hotkey,
            kill_hotkey_registered: hk_ok,
            kill_hotkey_error: hk_err,
            screenshot_max_width: s.control_screenshot_max_width.clamp(640, 3840),
            screenshot_quality: s.control_screenshot_quality.clamp(30, 95),
            overlay_enabled: s.control_overlay_enabled,
            browser_path: s.control_browser_path,
            browser_cdp_port: s.control_browser_cdp_port,
            is_active_recently,
            last_action_ts: if last_ts > 0 { Some(last_ts) } else { None },
            last_capture: self.last_capture(),
            browser,
        }
    }

    pub fn shutdown(&self) {
        let next = self.kill_tx.borrow().wrapping_add(1);
        let _ = self.kill_tx.send(next);
        let _ = self.hotkey_tx.send(None);
        overlay::set_off();
        input::release_all_inputs();
        browser_cdp::stop_managed_browser_sync(self);
    }
}

fn load_audit_tail(path: &PathBuf, limit: usize) -> VecDeque<ControlAuditEntry> {
    let mut ring = VecDeque::new();
    let Ok(file) = fs::File::open(path) else {
        return ring;
    };
    let reader = BufReader::new(file);
    for line in reader.lines().map_while(Result::ok) {
        if let Ok(entry) = serde_json::from_str::<ControlAuditEntry>(&line) {
            ring.push_back(entry);
            while ring.len() > limit {
                ring.pop_front();
            }
        }
    }
    ring
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_control_mode_parse() {
        assert_eq!(ControlMode::parse("off"), ControlMode::Off);
        assert_eq!(ControlMode::parse("observe"), ControlMode::Observe);
        assert_eq!(ControlMode::parse("FULL"), ControlMode::Full);
        assert_eq!(ControlMode::parse("bogus"), ControlMode::Off);
    }

    #[test]
    fn test_control_gates_and_kill_switch() {
        let tmp = std::env::temp_dir().join(format!("veron_ctrl_test_{}", uuid::Uuid::new_v4()));
        let paths = crate::session::paths::VeronPaths::in_dir(&tmp);
        let sm = Arc::new(SessionManager::with_paths(paths));
        let ctrl = ControlManager::new(Arc::clone(&sm));

        // Safe default: everything disabled.
        assert!(!ctrl.can_screen());
        assert!(!ctrl.can_input());
        assert!(!ctrl.can_browser());

        // Observe allows screen/browser but never input.
        let mut s = sm.get_settings();
        s.control_mode = "observe".to_string();
        s.control_screen_enabled = true;
        s.control_input_enabled = true;
        s.control_browser_enabled = true;
        sm.update_settings(s);
        assert!(ctrl.can_screen());
        assert!(ctrl.can_browser());
        assert!(!ctrl.can_input());

        // Full enables input too.
        let mut s = sm.get_settings();
        s.control_mode = "full".to_string();
        sm.update_settings(s);
        assert!(ctrl.can_input());

        // Kill-switch disarms everything and bumps generation.
        let rx = ctrl.subscribe_kill();
        let before = *rx.borrow();
        ctrl.trigger_kill_switch("unit_test");
        assert!(*rx.borrow() > before);
        assert!(!ctrl.can_screen());
        assert!(!ctrl.can_input());
        assert!(!ctrl.can_browser());

        let audit = ctrl.get_audit(10);
        assert!(!audit.is_empty());
        assert_eq!(audit[0].action, "kill_switch");

        let _ = fs::remove_dir_all(&tmp);
    }
}
