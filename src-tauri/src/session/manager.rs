use super::ansi::strip_ansi_escapes;
use super::paths::VeronPaths;
use super::storage::{
    load_or_init_configs, load_or_init_servers, load_or_init_settings, load_or_init_workspaces,
    read_json_encrypted,
};
use super::types::{
    default_owner_id, ActiveState, CaptureStats, NamedConfig, RemoteServer, Session, SessionInfo,
    VeronSettings, Workspace,
};
use crate::pty::PtyInstance;

use parking_lot::{Mutex, RwLock};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::broadcast;
use tracing::info;
use uuid::Uuid;

#[cfg(target_os = "windows")]
pub(crate) const DEFAULT_FALLBACK_CWD: &str = "C:\\";
#[cfg(not(target_os = "windows"))]
pub(crate) const DEFAULT_FALLBACK_CWD: &str = "/";

pub const FRIENDLY_SESSION_NAMES: &[&str] = &[
    "James", "Anne", "Margo", "Sam", "Leo", "Maya", "Felix", "Elena", "Lucas", "Clara", "Victor",
    "Diana", "Oscar", "Sofia", "Marcus", "Chloe", "Roman", "Eva", "David", "Iris", "Oliver",
    "Emma", "Liam", "Nora", "Arthur", "Stella", "Henry", "Luna", "Julian", "Grace",
];

pub fn extract_process_from_title(title: &str) -> Option<String> {
    let t = title.trim();
    if t.is_empty() {
        return None;
    }

    let candidate = if let Some(idx) = t.rfind(" - ") {
        &t[idx + 3..]
    } else if let Some(idx) = t.rfind(" : ") {
        &t[idx + 3..]
    } else {
        t
    };

    let trimmed = candidate.trim();
    let no_admin = trimmed
        .strip_prefix("Administrator:")
        .or_else(|| trimmed.strip_prefix("Администратор:"))
        .unwrap_or(trimmed)
        .trim();
    let lower_all = no_admin.to_lowercase();

    // 1. Direct shell window title checks
    if matches!(
        lower_all.as_str(),
        "windows powershell"
            | "windowspowershell"
            | "powershell"
            | "powershell 7"
            | "pwsh"
            | "cmd"
            | "cmd.exe"
            | "command prompt"
            | "командная строка"
            | "bash"
            | "zsh"
            | "sh"
            | "fish"
            | "wsl"
            | "terminal"
            | "windows terminal"
    ) || lower_all.starts_with("powershell ")
        || lower_all.starts_with("pwsh ")
        || lower_all.starts_with("mingw")
        || lower_all.starts_with("msys")
        || lower_all.starts_with("cygwin")
    {
        return None;
    }

    // 2. Shell prompt checks (e.g. "alice@hostname: ~" or "PS C:\Users\username>")
    if (no_admin.contains('@') && (no_admin.contains(':') || no_admin.contains('~')))
        || (lower_all.starts_with("ps ") && no_admin.contains('>'))
        || no_admin.starts_with('~')
        || no_admin == ">"
        || no_admin == "$"
        || no_admin == "#"
        || no_admin == "%"
    {
        return None;
    }

    // 3. Directory path checks (e.g. "C:\Users\username" or "/home/username/dev")
    let is_windows_drive_path = no_admin.len() >= 3
        && no_admin.as_bytes()[0].is_ascii_alphabetic()
        && no_admin.as_bytes()[1] == b':'
        && (no_admin.as_bytes()[2] == b'\\' || no_admin.as_bytes()[2] == b'/');

    if (is_windows_drive_path || no_admin.starts_with('/') || no_admin.starts_with('\\'))
        && !no_admin.contains(' ')
    {
        let norm = no_admin.replace('\\', "/");
        let file_name = norm.rsplit('/').next().unwrap_or(&norm).to_lowercase();
        if file_name.ends_with(".exe") || file_name.ends_with(".cmd") || file_name.ends_with(".bat")
        {
            let base = file_name
                .strip_suffix(".exe")
                .or_else(|| file_name.strip_suffix(".cmd"))
                .or_else(|| file_name.strip_suffix(".bat"))
                .unwrap_or(&file_name);
            return crate::ports::clean_process_name(base);
        }
        return None;
    }

    // 4. Tokenize command into words
    let words: Vec<&str> = no_admin.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }

    let first_word = words[0];
    if first_word.contains('@') || first_word.starts_with('~') {
        return None;
    }

    let clean_first = crate::ports::clean_process_name(first_word)?;

    if words.len() > 2
        && (clean_first == "npm"
            || clean_first == "pnpm"
            || clean_first == "yarn"
            || clean_first == "bun")
        && words[1] == "run"
        && !words[2].starts_with('-')
    {
        Some(format!("{} run {}", clean_first, words[2]))
    } else if words.len() > 1 && !words[1].starts_with('-') && !words[1].starts_with('/') {
        Some(format!("{} {}", clean_first, words[1]))
    } else {
        Some(clean_first)
    }
}

/// Patterns produced by OpenSSH client when a connection is dropped or reset.
/// Matches only genuine OpenSSH client disconnect lines anchored to the start
/// of a line so normal terminal output or logs never kill live sessions.
pub fn is_ssh_disconnect_output(data: &[u8]) -> bool {
    const LINE_PREFIXES: &[&[u8]] = &[
        b"client_loop: send disconnect",
        b"packet_write_wait: Connection to ",
        b"Timeout, server ",
        b"ssh: connect to host ",
    ];
    const CLOSED_SUFFIX: &[u8] = b" closed by remote host";

    for raw_line in data.split(|&b| b == b'\n' || b == b'\r') {
        let line = raw_line;
        if LINE_PREFIXES.iter().any(|p| line.starts_with(p)) {
            return true;
        }
        if line.starts_with(b"Connection to ")
            && line
                .windows(CLOSED_SUFFIX.len())
                .any(|w| w == CLOSED_SUFFIX)
        {
            return true;
        }
    }
    false
}

/// Watches the session output for OpenSSH disconnect messages.
///
/// On Windows, OpenSSH frequently hangs on teardown when a connection resets
/// (especially with reverse tunnels or port forwarding active). If we wait for
/// the child process to exit on its own, it never does: the session stays
/// "alive", `try_wait` returns `None`, and auto-reconnect never triggers.
///
/// By detecting the OpenSSH disconnect signature in the output stream, we can
/// wait briefly to see if ssh exits on its own, and otherwise mark the session
/// as failed, store code 255, and terminate the hung process off the async runtime.
fn spawn_ssh_disconnect_watcher(
    mut output_rx: broadcast::Receiver<crate::session::OutputChunk>,
    pty: Arc<Mutex<PtyInstance>>,
    last_exit_code: Arc<std::sync::atomic::AtomicI32>,
    session_id: String,
) {
    tokio::spawn(async move {
        let mut tail: Vec<u8> = Vec::with_capacity(256);

        loop {
            match output_rx.recv().await {
                Ok(chunk) => {
                    let mut combined = tail.clone();
                    combined.extend_from_slice(&chunk.data);

                    if is_ssh_disconnect_output(&combined) {
                        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                        let exited = pty.lock().try_wait();
                        if let Some(code) = exited {
                            last_exit_code.store(code, std::sync::atomic::Ordering::Relaxed);
                            break;
                        }
                        tracing::warn!(
                            "SSH disconnect detected in session {} output. Terminating hung process.",
                            session_id
                        );
                        last_exit_code.store(255, std::sync::atomic::Ordering::Relaxed);
                        let pty_kill = Arc::clone(&pty);
                        let _ = tokio::task::spawn_blocking(move || {
                            let mut p = pty_kill.lock();
                            p.running.store(false, std::sync::atomic::Ordering::Relaxed);
                            p.kill();
                        })
                        .await;
                        break;
                    }

                    let keep_len = chunk.data.len().min(128);
                    tail.clear();
                    tail.extend_from_slice(&chunk.data[chunk.data.len() - keep_len..]);
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

/// Decodes an OSC 7 (`file://host/path`) or OSC 9;9 (`C:\path`) working directory payload.
pub fn parse_osc_cwd(osc_kind: u8, payload: &str) -> Option<String> {
    let trimmed = payload.trim();
    if trimmed.is_empty() {
        return None;
    }

    match osc_kind {
        // OSC 7: file://<host>/<drive>/<dir> or file://<host>/<dir>
        7 => {
            let rest = trimmed.strip_prefix("file://")?;
            let path_part = {
                let idx = rest.find('/')?;
                &rest[idx..]
            };
            let decoded = percent_decode(path_part);
            // Windows file URLs arrive as `/C:/Users/...` -> strip leading `/`
            let normalized = if decoded.len() >= 3
                && decoded.as_bytes()[0] == b'/'
                && decoded.as_bytes()[1].is_ascii_alphabetic()
                && decoded.as_bytes()[2] == b':'
            {
                decoded[1..].replace('/', "\\")
            } else {
                decoded
            };
            if normalized.is_empty() {
                None
            } else {
                Some(normalized)
            }
        }
        // OSC 9;9: Windows Terminal / PowerShell CWD notification (`9;9;C:\path`)
        9 => {
            let path = trimmed.strip_prefix("9;")?.trim();
            if path.is_empty() {
                None
            } else {
                Some(path.to_string())
            }
        }
        _ => None,
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Follows OSC 0 / OSC 2 titles and OSC 7 / OSC 9;9 live working directory
/// announcements from a session.
///
/// The parser is tied to the output stream, not to the PTY: a reconnected
/// session keeps both its scrollback and this task, and the new SSH process
/// simply starts feeding the same stream.
fn spawn_title_parser(
    mut output_rx: broadcast::Receiver<crate::session::OutputChunk>,
    active_title: Arc<Mutex<Option<String>>>,
    live_cwd: Arc<Mutex<String>>,
) {
    tokio::spawn(async move {
        let mut osc_buf: Vec<u8> = Vec::new();
        let mut osc_kind: Option<u8> = None;

        loop {
            match output_rx.recv().await {
                Ok(chunk) => {
                    // Parse OSC 0 / 2 (title) and OSC 7 / 9;9 (CWD) sequences
                    let data = &chunk.data;
                    let mut i = 0;
                    while i < data.len() {
                        if osc_kind.is_none() {
                            if data[i] == 0x1b && i + 3 < data.len() && data[i + 1] == b']' {
                                let kind = match (data[i + 2], data[i + 3]) {
                                    (b'0', b';') => Some(0u8),
                                    (b'2', b';') => Some(2u8),
                                    (b'7', b';') => Some(7u8),
                                    (b'9', b';') => Some(9u8),
                                    _ => None,
                                };
                                if let Some(k) = kind {
                                    osc_kind = Some(k);
                                    osc_buf.clear();
                                    i += 4;
                                    continue;
                                }
                            }
                        } else if let Some(kind) = osc_kind {
                            if data[i] == 0x07
                                || (data[i] == 0x1b && i + 1 < data.len() && data[i + 1] == b'\\')
                            {
                                osc_kind = None;
                                if let Ok(raw) = std::str::from_utf8(&osc_buf) {
                                    match kind {
                                        0 | 2 => {
                                            let proc = extract_process_from_title(raw);
                                            *active_title.lock() = proc;
                                        }
                                        7 | 9 => {
                                            if let Some(cwd) = parse_osc_cwd(kind, raw) {
                                                *live_cwd.lock() = cwd;
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                                osc_buf.clear();
                                if data[i] == 0x1b {
                                    i += 2;
                                    continue;
                                }
                            } else if osc_buf.len() < 512 {
                                osc_buf.push(data[i]);
                            } else {
                                osc_kind = None;
                                osc_buf.clear();
                            }
                        }
                        i += 1;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(missed)) => {
                    tracing::warn!("Session history buffer lagged by {} messages", missed);
                    continue;
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

pub struct SessionManager {
    pub(crate) sessions: Arc<RwLock<HashMap<String, Arc<Session>>>>,
    pub(crate) workspaces: Arc<RwLock<Vec<Workspace>>>,
    pub(crate) active_state: Arc<RwLock<ActiveState>>,
    /// The layout of the data directory: the owner of every path.
    pub(crate) paths: VeronPaths,
    /// Transparent AES-256-GCM + DPAPI/owner-only vault for persisted state.
    pub(crate) vault: crate::crypto::StateVault,
    pub(crate) settings: Arc<RwLock<VeronSettings>>,
    pub(crate) servers: Arc<RwLock<Vec<RemoteServer>>>,
    pub(crate) configs: Arc<RwLock<Vec<NamedConfig>>>,
    pub(crate) capture_stats: Arc<RwLock<CaptureStats>>,
    pub(crate) active_capture_syncs: Arc<parking_lot::Mutex<std::collections::HashSet<String>>>,
}

impl SessionManager {
    #[allow(dead_code)]
    pub fn new() -> Self {
        Self::with_paths(VeronPaths::resolve(None))
    }

    /// Builds a manager whose state lives in the given layout.
    ///
    /// The production entry point uses [`VeronPaths::resolve`]; the tests
    /// point it at a temporary directory.
    pub fn with_paths(paths: VeronPaths) -> Self {
        let _ = std::fs::create_dir_all(paths.root());
        let _ = crate::win_platform::restrict_path_to_current_user(paths.root());
        let _ = std::fs::create_dir_all(paths.captures());
        let _ = crate::win_platform::restrict_path_to_current_user(&paths.captures());
        // The downloads of the built-in browser land next to the captures.
        let _ = std::fs::create_dir_all(paths.downloads());

        let vault = match crate::crypto::StateVault::load_or_create(paths.root()) {
            Ok(v) => v,
            Err(err) => {
                tracing::warn!(
                    "Failed to initialize StateVault ({}), falling back to ephemeral key",
                    err
                );
                crate::crypto::StateVault::ephemeral()
            }
        };

        let settings_file = paths.settings_file();
        let servers_file = paths.servers_file();
        let configs_file = paths.configs_file();
        let workspaces_file = paths.workspaces_file();
        let capture_stats_file = paths.capture_stats_file();

        let settings = load_or_init_settings(&settings_file, &vault);
        let servers = load_or_init_servers(&servers_file, &vault);
        let configs = load_or_init_configs(&configs_file, &vault);
        let capture_stats = read_json_encrypted::<CaptureStats>(&capture_stats_file, &vault)
            .ok()
            .flatten()
            .unwrap_or_default();

        let default_cwd = settings
            .default_cwd
            .as_ref()
            .filter(|p| !p.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| {
                std::env::var("USERPROFILE")
                    .or_else(|_| std::env::var("HOME"))
                    .ok()
                    .filter(|p| !p.trim().is_empty() && std::path::Path::new(p).is_dir())
                    .or_else(|| {
                        std::env::current_dir()
                            .ok()
                            .map(|p| p.to_string_lossy().to_string())
                    })
                    .unwrap_or_else(|| DEFAULT_FALLBACK_CWD.to_string())
            });

        let mut workspaces = load_or_init_workspaces(&workspaces_file, &default_cwd, &vault);
        if let Some(ref custom_cwd) = settings.default_cwd {
            if !custom_cwd.trim().is_empty() {
                if let Some(ws) = workspaces.iter_mut().find(|w| w.id == "default") {
                    if ws.path != *custom_cwd {
                        ws.path = custom_cwd.clone();
                    }
                }
            }
        }

        Self {
            sessions: Arc::new(RwLock::new(HashMap::new())),
            workspaces: Arc::new(RwLock::new(workspaces)),
            active_state: Arc::new(RwLock::new(ActiveState {
                workspace_id: Some("default".to_string()),
                session_id: None,
            })),
            paths,
            vault,
            settings: Arc::new(RwLock::new(settings)),
            servers: Arc::new(RwLock::new(servers)),
            configs: Arc::new(RwLock::new(configs)),
            capture_stats: Arc::new(RwLock::new(capture_stats)),
            active_capture_syncs: Arc::new(parking_lot::Mutex::new(
                std::collections::HashSet::new(),
            )),
        }
    }

    /// The layout of the state.
    pub fn paths(&self) -> &VeronPaths {
        &self.paths
    }

    /// Builds a manager whose state lives next to `captures_dir`.
    ///
    /// The tests point the state at a temporary directory this way; the
    /// production entry point uses [`SessionManager::with_paths`].
    #[cfg(test)]
    pub fn with_captures_dir(captures_dir: std::path::PathBuf) -> Self {
        let root = captures_dir
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        Self::with_paths(VeronPaths::in_dir(root))
    }

    pub fn sync_remote_captures(
        &self,
        server: &RemoteServer,
    ) -> Result<crate::captures::RemoteCapturesSyncResult, String> {
        {
            let mut syncs = self.active_capture_syncs.lock();
            if !syncs.insert(server.id.clone()) {
                return Ok(crate::captures::RemoteCapturesSyncResult {
                    server_id: server.id.clone(),
                    server_name: server.name.clone(),
                    synced_count: 0,
                    total_bytes: 0,
                    skipped_count: 0,
                    filenames: Vec::new(),
                });
            }
        }

        let captures_dir = self.paths.captures();
        let res = crate::captures::sync_remote_captures_to_local(server, &captures_dir);
        self.active_capture_syncs.lock().remove(&server.id);
        res
    }

    pub fn clear_remote_captures(
        &self,
        server: &RemoteServer,
        target_filename: Option<&str>,
    ) -> Result<crate::captures::RemoteCapturesClearResult, String> {
        crate::captures::clear_remote_captures(server, target_filename)
    }

    pub fn generate_unique_session_name(&self) -> String {
        let sessions = self.sessions.read();
        let used_names: std::collections::HashSet<String> = sessions
            .values()
            .map(|s| s.name.trim().to_string())
            .collect();

        for &name in FRIENDLY_SESSION_NAMES {
            if !used_names.contains(name) {
                return name.to_string();
            }
        }

        let mut counter = 2;
        loop {
            for &name in FRIENDLY_SESSION_NAMES {
                let candidate = format!("{} {}", name, counter);
                if !used_names.contains(&candidate) {
                    return candidate;
                }
            }
            counter += 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_session(
        &self,
        shell: Option<String>,
        cwd: Option<String>,
        name: Option<String>,
        workspace_id: Option<String>,
        init_cmd: Option<String>,
        server_id: Option<String>,
        owner_id: Option<String>,
        rows: u16,
        cols: u16,
    ) -> Result<SessionInfo, Box<dyn std::error::Error + Send + Sync>> {
        self.create_session_with_restore(
            None,
            shell,
            cwd,
            name,
            workspace_id,
            init_cmd,
            server_id,
            owner_id,
            rows,
            cols,
            None,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_session_with_restore(
        &self,
        forced_id: Option<String>,
        shell: Option<String>,
        cwd: Option<String>,
        name: Option<String>,
        workspace_id: Option<String>,
        init_cmd: Option<String>,
        server_id: Option<String>,
        owner_id: Option<String>,
        rows: u16,
        cols: u16,
        restored_scrollback: Option<Vec<u8>>,
        restored_command: Option<String>,
    ) -> Result<SessionInfo, Box<dyn std::error::Error + Send + Sync>> {
        let owner = owner_id.unwrap_or_else(default_owner_id);
        let shell_cmd = shell.unwrap_or_else(|| {
            if cfg!(target_os = "windows") {
                "powershell.exe".to_string()
            } else {
                "bash".to_string()
            }
        });

        let ws_id = workspace_id.unwrap_or_else(|| "default".to_string());

        let (current_dir, is_antigravity) = {
            let workspaces = self.workspaces.read();
            let ws = workspaces.iter().find(|w| w.id == ws_id);
            let dir = cwd
                .or_else(|| {
                    ws.and_then(|w| {
                        if !w.path.is_empty() {
                            Some(w.path.clone())
                        } else {
                            None
                        }
                    })
                })
                .unwrap_or_else(|| self.get_default_cwd());
            let is_agy = ws
                .map(|w| w.kind.as_deref() == Some("antigravity"))
                .unwrap_or(false);
            (dir, is_agy)
        };

        let id = forced_id
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let session_name = name.unwrap_or_else(|| {
            if is_antigravity {
                "Antigravity".to_string()
            } else {
                self.generate_unique_session_name()
            }
        });

        let (output, output_rx) = crate::session::output::SessionOutput::new();
        if let Some(sb) = restored_scrollback {
            if !sb.is_empty() {
                let mut seeded = Vec::with_capacity(sb.len() + 64);
                seeded.extend_from_slice(&sb);
                seeded
                    .extend_from_slice(b"\r\n\x1b[90m--- Session restored by Veron ---\x1b[0m\r\n");
                output.seed_history(&seeded);
            }
        }

        let active_title = Arc::new(Mutex::new(None));
        let live_cwd = Arc::new(Mutex::new(current_dir.clone()));
        let last_exit_code = Arc::new(std::sync::atomic::AtomicI32::new(0));
        let restored_cmd_arc = Arc::new(Mutex::new(restored_command));

        let pty = PtyInstance::spawn(&shell_cmd, Some(&current_dir), rows, cols, output.clone())?;

        // Parse OSC 0 / 2 (titles) and OSC 7 / 9;9 (live CWD) from PTY output.
        // The scrollback itself is written by the PTY reader, before the
        // chunks reach the broadcast channel.
        spawn_title_parser(output_rx, active_title.clone(), live_cwd.clone());

        let pty_mutex = Arc::new(Mutex::new(pty));

        if server_id.is_some() {
            spawn_ssh_disconnect_watcher(
                output.subscribe(),
                pty_mutex.clone(),
                last_exit_code.clone(),
                id.clone(),
            );
        }

        let effective_cmd = init_cmd.or_else(|| {
            if is_antigravity {
                Some("agy\r".to_string())
            } else {
                None
            }
        });

        if let Some(cmd) = effective_cmd {
            let pty_clone = pty_mutex.clone();
            tokio::spawn(async move {
                tokio::time::sleep(tokio::time::Duration::from_millis(600)).await;
                let pty = pty_clone.lock();
                let _ = pty.write_input(cmd.as_bytes());
            });
        }

        let session = Arc::new(Session {
            id: id.clone(),
            name: session_name,
            shell: shell_cmd,
            cwd: current_dir,
            live_cwd,
            workspace_id: ws_id.clone(),
            server_id,
            owner_id: owner,
            created_at: chrono::Utc::now().timestamp(),
            output,
            pty: pty_mutex,
            active_title,
            last_exit_code,
            restored_command: restored_cmd_arc,
        });

        let info = session.to_info();
        self.sessions.write().insert(id.clone(), session);
        self.set_active_state(Some(ws_id), Some(id));
        Ok(info)
    }

    pub fn clear_restored_command(&self, id: &str) -> bool {
        if let Some(session) = self.get_session(id) {
            *session.restored_command.lock() = None;
            true
        } else {
            false
        }
    }

    /// Restarts the SSH process of a remote session under the same session id.
    ///
    /// The scrollback and the live stream are kept, so the pane that is
    /// already open does not have to remount: its websocket stays subscribed
    /// to the same output and the new `ssh` process continues the stream. The
    /// client only has to call this when the old process is gone — the exit
    /// code tells it whether the connection dropped or the user left on
    /// purpose.
    pub fn restart_session(&self, id: &str, shell_cmd: &str) -> Result<SessionInfo, String> {
        let previous = self
            .get_session(id)
            .ok_or_else(|| "Session not found".to_string())?;

        if previous.server_id.is_none() {
            return Err("Only remote sessions can be reconnected".to_string());
        }

        let (rows, cols) = {
            let pty = previous.pty.lock();
            (pty.rows, pty.cols)
        };

        {
            let mut pty = previous.pty.lock();
            pty.kill();
        }

        let pty = PtyInstance::spawn(
            shell_cmd,
            Some(&previous.cwd),
            rows,
            cols,
            previous.output.clone(),
        )
        .map_err(|e| e.to_string())?;

        // The next exit code belongs to the new process.
        previous
            .last_exit_code
            .store(0, std::sync::atomic::Ordering::Relaxed);

        let pty_mutex = Arc::new(Mutex::new(pty));
        spawn_ssh_disconnect_watcher(
            previous.output.subscribe(),
            pty_mutex.clone(),
            previous.last_exit_code.clone(),
            previous.id.clone(),
        );

        let session = Arc::new(Session {
            id: previous.id.clone(),
            name: previous.name.clone(),
            shell: shell_cmd.to_string(),
            cwd: previous.cwd.clone(),
            live_cwd: previous.live_cwd.clone(),
            workspace_id: previous.workspace_id.clone(),
            server_id: previous.server_id.clone(),
            owner_id: previous.owner_id.clone(),
            created_at: previous.created_at,
            output: previous.output.clone(),
            pty: pty_mutex,
            active_title: previous.active_title.clone(),
            last_exit_code: previous.last_exit_code.clone(),
            restored_command: previous.restored_command.clone(),
        });

        let info = session.to_info();
        self.sessions.write().insert(id.to_string(), session);
        Ok(info)
    }

    pub fn get_session(&self, id: &str) -> Option<Arc<Session>> {
        self.sessions.read().get(id).cloned()
    }

    pub fn list_sessions(&self) -> Vec<SessionInfo> {
        let sessions = self.sessions.read();

        // One process snapshot for all sessions. On Windows a snapshot
        // enumerates every process in the system, so taking one per session
        // made the three-second poll scale with the number of panes.
        let root_pids: Vec<u32> = sessions
            .values()
            .filter_map(|s| s.pty.lock().process_id())
            .collect();
        let tree = if root_pids.is_empty() {
            crate::ports::ProcessTree::default()
        } else {
            crate::ports::get_process_tree(&root_pids)
        };

        let mut list: Vec<SessionInfo> = sessions
            .values()
            .map(|s| s.to_info_with_tree(&tree))
            .collect();
        list.sort_by_key(|s| s.created_at);
        list
    }

    pub fn close_session(&self, id: &str) -> bool {
        let session = {
            let mut sessions = self.sessions.write();
            sessions.remove(id)
        };

        if let Some(session) = session {
            let mut pty = session.pty.lock();
            pty.kill();
            info!("Closed session: {}", id);
            true
        } else {
            false
        }
    }

    pub fn close_all(&self) {
        let sessions_to_kill: Vec<(String, Arc<Session>)> = {
            let mut sessions = self.sessions.write();
            sessions.drain().collect()
        };

        if !sessions_to_kill.is_empty() {
            info!(
                "Closing all {} active terminal sessions...",
                sessions_to_kill.len()
            );
            for (id, session) in sessions_to_kill {
                let mut pty = session.pty.lock();
                pty.kill();
                info!("Cleaned up session process tree for {}", id);
            }
        }
    }

    pub fn rename_session(&self, id: &str, new_name: &str) -> bool {
        let mut sessions = self.sessions.write();
        if let Some(session) = sessions.get(id) {
            let updated = Arc::new(Session {
                id: session.id.clone(),
                name: new_name.trim().to_string(),
                shell: session.shell.clone(),
                cwd: session.cwd.clone(),
                live_cwd: session.live_cwd.clone(),
                workspace_id: session.workspace_id.clone(),
                server_id: session.server_id.clone(),
                owner_id: session.owner_id.clone(),
                created_at: session.created_at,
                output: session.output.clone(),
                pty: session.pty.clone(),
                active_title: session.active_title.clone(),
                last_exit_code: session.last_exit_code.clone(),
                restored_command: session.restored_command.clone(),
            });
            sessions.insert(id.to_string(), updated);
            true
        } else {
            false
        }
    }

    pub fn write_input(&self, id: &str, data: &[u8]) -> Result<(), String> {
        if let Some(session) = self.get_session(id) {
            if data.contains(&b'\r') || data.contains(&b'\n') {
                *session.restored_command.lock() = None;
            }
            let pty = session.pty.lock();
            pty.write_input(data)
                .map_err(|e| format!("Failed to write to PTY: {}", e))?;
            Ok(())
        } else {
            Err("Session not found".to_string())
        }
    }

    pub fn resize_session(&self, id: &str, rows: u16, cols: u16) -> Result<(), String> {
        if let Some(session) = self.get_session(id) {
            let mut pty = session.pty.lock();
            pty.resize(rows, cols)
                .map_err(|e| format!("Failed to resize PTY: {}", e))?;
            Ok(())
        } else {
            Err("Session not found".to_string())
        }
    }

    pub fn get_session_history(&self, id: &str, strip_ansi: bool) -> Option<(Vec<u8>, String)> {
        let session = self.get_session(id)?;
        let raw_bytes = session.output.raw();
        let session_name = session.name.clone();
        if strip_ansi {
            let text = strip_ansi_escapes(&raw_bytes);
            Some((text.into_bytes(), session_name))
        } else {
            Some((raw_bytes, session_name))
        }
    }
}

impl Drop for SessionManager {
    fn drop(&mut self) {
        self.close_all();
    }
}
