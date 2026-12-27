//! Native application launcher (zero PowerShell overhead) and Win32 window
//! orchestration (`focus`, `maximize`, `minimize`, `restore`, `close`,
//! `snap_*`, `center`, `move_monitor`, `move_resize`, `wait_window`, `launch`).

use serde::Serialize;
use std::path::Path;
#[cfg(not(windows))]
use tokio::sync::watch;

#[derive(Debug, Clone, Serialize)]
pub struct LaunchResult {
    pub launched: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    pub method: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedLaunch {
    pub target: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub alias: Option<String>,
}

/// Validates a launch target string against control characters and UNC network paths.
pub fn validate_launch_target(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Launch target cannot be empty".to_string());
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err("Launch target contains disallowed control characters".to_string());
    }
    if trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
        return Err("UNC network paths are blocked for native launch".to_string());
    }
    Ok(trimmed.to_string())
}

/// Resolves an optional alias from `<data_dir>/apps.json`.
///
/// Supported JSON shapes:
/// - `{ "obs": "C:\\Program Files\\obs-studio\\bin\\64bit\\obs64.exe" }`
/// - `{ "obs": { "path": "C:\\...\\obs64.exe", "args": ["--startreplaybuffer"], "cwd": "..." } }`
pub fn resolve_alias_from_json(
    raw_json: &str,
    target: &str,
    extra_args: &[String],
    cwd: Option<&str>,
) -> Option<ResolvedLaunch> {
    let key = target.trim().to_ascii_lowercase();
    let map = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(raw_json).ok()?;
    let val = map.iter().find(|(k, _)| k.to_ascii_lowercase() == key)?.1;

    if let Some(cmd_str) = val.as_str() {
        let validated = validate_launch_target(cmd_str).ok()?;
        return Some(ResolvedLaunch {
            target: validated,
            args: extra_args.to_vec(),
            cwd: cwd.map(str::to_string),
            alias: Some(key),
        });
    }

    if let Some(obj) = val.as_object() {
        let path = obj.get("path").or_else(|| obj.get("target"))?.as_str()?;
        let validated = validate_launch_target(path).ok()?;
        let mut args: Vec<String> = obj
            .get("args")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|i| i.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        args.extend(extra_args.iter().cloned());
        let resolved_cwd = cwd
            .map(str::to_string)
            .or_else(|| obj.get("cwd").and_then(|v| v.as_str()).map(str::to_string));
        return Some(ResolvedLaunch {
            target: validated,
            args,
            cwd: resolved_cwd,
            alias: Some(key),
        });
    }

    None
}

fn resolve_launch(
    target: &str,
    args: &[String],
    cwd: Option<&str>,
    data_dir: &Path,
) -> Result<ResolvedLaunch, String> {
    let clean = validate_launch_target(target)?;
    let apps_file = data_dir.join("apps.json");
    if let Ok(raw) = std::fs::read_to_string(&apps_file) {
        if let Some(resolved) = resolve_alias_from_json(&raw, &clean, args, cwd) {
            return Ok(resolved);
        }
    }
    Ok(ResolvedLaunch {
        target: clean,
        args: args.to_vec(),
        cwd: cwd
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        alias: None,
    })
}

fn is_http_url(target: &str) -> bool {
    let lower = target.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// Launches an application, executable, file, or URL natively without spawning PowerShell.
pub fn launch_app(
    target: &str,
    args: &[String],
    cwd: Option<&str>,
    data_dir: &Path,
) -> Result<LaunchResult, String> {
    let resolved = resolve_launch(target, args, cwd, data_dir)?;

    if is_http_url(&resolved.target) && resolved.args.is_empty() {
        crate::ports::open_browser_url(&resolved.target)?;
        return Ok(LaunchResult {
            launched: resolved.target,
            alias: resolved.alias,
            pid: None,
            method: "url".to_string(),
        });
    }

    spawn_native(&resolved)
}

#[cfg(windows)]
fn spawn_native(resolved: &ResolvedLaunch) -> Result<LaunchResult, String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

    let lower = resolved.target.to_ascii_lowercase();
    let target_path = Path::new(&resolved.target);
    let is_direct_exe = lower.ends_with(".exe")
        || lower.ends_with(".com")
        || (!resolved.args.is_empty() && !lower.ends_with(".bat") && !lower.ends_with(".cmd"))
        || (!target_path.is_dir() && which::which(&resolved.target).is_ok());

    if lower.ends_with(".bat") || lower.ends_with(".cmd") {
        let mut cmd = Command::new("cmd.exe");
        cmd.arg("/C").arg(&resolved.target).args(&resolved.args);
        if let Some(ref dir) = resolved.cwd {
            cmd.current_dir(dir);
        }
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);
        let child = cmd
            .spawn()
            .map_err(|e| format!("Failed to launch '{}': {}", resolved.target, e))?;
        return Ok(LaunchResult {
            launched: resolved.target.clone(),
            alias: resolved.alias.clone(),
            pid: Some(child.id()),
            method: "cmd".to_string(),
        });
    }

    if is_direct_exe {
        let mut cmd = Command::new(&resolved.target);
        cmd.args(&resolved.args);
        if let Some(ref dir) = resolved.cwd {
            cmd.current_dir(dir);
        }
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
        let child = cmd
            .spawn()
            .map_err(|e| format!("Failed to launch '{}': {}", resolved.target, e))?;
        return Ok(LaunchResult {
            launched: resolved.target.clone(),
            alias: resolved.alias.clone(),
            pid: Some(child.id()),
            method: "spawn".to_string(),
        });
    }

    // Fallback for shortcuts (.lnk), documents, folders, and registered app names
    // via Win32 ShellExecuteW — zero PowerShell / cmd.exe overhead.
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut std::ffi::c_void,
            lpOperation: *const u16,
            lpFile: *const u16,
            lpParameters: *const u16,
            lpDirectory: *const u16,
            nShowCmd: i32,
        ) -> isize;
    }

    let op: Vec<u16> = "open\0".encode_utf16().collect();
    let file: Vec<u16> = format!("{}\0", resolved.target).encode_utf16().collect();
    let params_str = if resolved.args.is_empty() {
        None
    } else {
        Some(
            resolved
                .args
                .iter()
                .map(|a| {
                    if a.contains(' ') || a.contains('"') {
                        format!("\"{}\"", a.replace('"', "\\\""))
                    } else {
                        a.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(" "),
        )
    };
    let params_w: Option<Vec<u16>> = params_str
        .as_deref()
        .map(|s| format!("{}\0", s).encode_utf16().collect());
    let dir_w: Option<Vec<u16>> = resolved
        .cwd
        .as_deref()
        .map(|s| format!("{}\0", s).encode_utf16().collect());

    let res = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            params_w.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()),
            dir_w.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()),
            1, // SW_SHOWNORMAL
        )
    };

    if res > 32 {
        Ok(LaunchResult {
            launched: resolved.target.clone(),
            alias: resolved.alias.clone(),
            pid: None,
            method: "shell_execute".to_string(),
        })
    } else {
        Err(format!(
            "ShellExecuteW failed to launch '{}' (code {})",
            resolved.target, res
        ))
    }
}

#[cfg(not(windows))]
fn spawn_native(resolved: &ResolvedLaunch) -> Result<LaunchResult, String> {
    use std::process::Command;
    let mut cmd = Command::new(&resolved.target);
    cmd.args(&resolved.args);
    if let Some(ref dir) = resolved.cwd {
        cmd.current_dir(dir);
    }
    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed to launch '{}': {}", resolved.target, e))?;
    Ok(LaunchResult {
        launched: resolved.target.clone(),
        alias: resolved.alias.clone(),
        pid: Some(child.id()),
        method: "spawn".to_string(),
    })
}

/// Returns true if the requested `window_op` only observes state (does not mutate windows or launch apps).
pub fn is_readonly_window_op(op: &str) -> bool {
    matches!(
        op.trim().to_ascii_lowercase().as_str(),
        "wait_window" | "wait"
    )
}

#[cfg(windows)]
mod win {
    use super::{launch_app, Path};
    use crate::control::input::{focus_window, list_windows};
    use std::mem::size_of;
    use std::ptr;
    use std::time::{Duration, Instant};
    use tokio::sync::watch;
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
    };
    use windows_sys::Win32::UI::HiDpi::{
        SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT,
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetSystemMetrics, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
        IsWindow, MoveWindow, PostMessageW, ShowWindow, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
        SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, WM_CLOSE,
    };

    const MONITORINFOF_PRIMARY: u32 = 1;

    struct ThreadDpiGuard(DPI_AWARENESS_CONTEXT);
    impl ThreadDpiGuard {
        fn enter() -> Self {
            unsafe {
                Self(SetThreadDpiAwarenessContext(
                    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
                ))
            }
        }
    }
    impl Drop for ThreadDpiGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    SetThreadDpiAwarenessContext(self.0);
                }
            }
        }
    }

    pub fn virtual_screen_rect() -> [i32; 4] {
        let _dpi = ThreadDpiGuard::enter();
        unsafe {
            [
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1),
                GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1),
            ]
        }
    }

    pub fn get_window_title(hwnd_raw: i64) -> String {
        let hwnd = hwnd_raw as isize as HWND;
        if hwnd.is_null() {
            return String::new();
        }
        unsafe {
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 {
                return String::new();
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if copied <= 0 {
                return String::new();
            }
            String::from_utf16_lossy(&buf[..copied as usize])
        }
    }

    pub fn get_window_rect(hwnd_raw: i64) -> [i32; 4] {
        let _dpi = ThreadDpiGuard::enter();
        let hwnd = hwnd_raw as isize as HWND;
        if hwnd.is_null() {
            return [0, 0, 0, 0];
        }
        unsafe {
            let mut r = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetWindowRect(hwnd, &mut r) != 0 {
                [
                    r.left,
                    r.top,
                    (r.right - r.left).max(0),
                    (r.bottom - r.top).max(0),
                ]
            } else {
                [0, 0, 0, 0]
            }
        }
    }

    pub fn resolve_hwnd(window: Option<&str>, hwnd: Option<i64>) -> Result<i64, String> {
        if let Some(h) = hwnd {
            let ptr_h = h as isize as HWND;
            if ptr_h.is_null() || unsafe { IsWindow(ptr_h) } == 0 {
                return Err(format!("Invalid or closed window handle: {}", h));
            }
            return Ok(h);
        }
        if let Some(pattern) = window {
            let pat = pattern.trim();
            if !pat.is_empty() && !pat.eq_ignore_ascii_case("active") {
                let needle = pat.to_lowercase();
                let wins = list_windows()?;
                if let Some(w) = wins
                    .into_iter()
                    .find(|w| w.title.to_lowercase().contains(&needle))
                {
                    return Ok(w.hwnd);
                }
                return Err(format!("Window not found matching '{}'", pat));
            }
        }
        let fg = unsafe { GetForegroundWindow() };
        if fg.is_null() {
            return Err("No active foreground window".to_string());
        }
        Ok(fg as isize as i64)
    }

    struct MonitorWorkArea {
        rect: [i32; 4],
        work_rect: [i32; 4],
        primary: bool,
    }

    fn list_monitor_work_areas() -> Vec<MonitorWorkArea> {
        unsafe extern "system" fn cb(
            hmon: HMONITOR,
            _hdc: HDC,
            _rect: *mut RECT,
            data: LPARAM,
        ) -> BOOL {
            let out = &mut *(data as *mut Vec<MonitorWorkArea>);
            let mut info: MONITORINFOEXW = std::mem::zeroed();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(hmon, &mut info.monitorInfo) != 0 {
                let r = info.monitorInfo.rcMonitor;
                let w = info.monitorInfo.rcWork;
                out.push(MonitorWorkArea {
                    rect: [
                        r.left,
                        r.top,
                        (r.right - r.left).max(0),
                        (r.bottom - r.top).max(0),
                    ],
                    work_rect: [
                        w.left,
                        w.top,
                        (w.right - w.left).max(0),
                        (w.bottom - w.top).max(0),
                    ],
                    primary: (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0,
                });
            }
            1
        }

        let _dpi = ThreadDpiGuard::enter();
        let mut out = Vec::new();
        unsafe {
            EnumDisplayMonitors(
                ptr::null_mut(),
                ptr::null(),
                Some(cb),
                &mut out as *mut Vec<MonitorWorkArea> as LPARAM,
            );
        }
        out
    }

    fn pick_monitor_work_rect(monitor_idx: Option<usize>, fallback_rect: [i32; 4]) -> [i32; 4] {
        let mons = list_monitor_work_areas();
        if let Some(idx) = monitor_idx {
            if let Some(m) = mons.get(idx) {
                return m.work_rect;
            }
        }
        let cx = fallback_rect[0] + fallback_rect[2] / 2;
        let cy = fallback_rect[1] + fallback_rect[3] / 2;
        if let Some(m) = mons.iter().find(|m| {
            cx >= m.rect[0]
                && cx < m.rect[0] + m.rect[2]
                && cy >= m.rect[1]
                && cy < m.rect[1] + m.rect[3]
        }) {
            return m.work_rect;
        }
        mons.iter()
            .find(|m| m.primary)
            .or_else(|| mons.first())
            .map(|m| m.work_rect)
            .unwrap_or_else(virtual_screen_rect)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn window_op(
        op: &str,
        window: Option<&str>,
        hwnd: Option<i64>,
        monitor: Option<usize>,
        rect: Option<[i32; 4]>,
        app: Option<&str>,
        args: &[String],
        cwd: Option<&str>,
        timeout_ms: u64,
        data_dir: &Path,
        kill_rx: &watch::Receiver<u64>,
    ) -> Result<serde_json::Value, String> {
        let op_l = op.trim().to_ascii_lowercase();

        if op_l == "launch" {
            let target = app
                .or(window)
                .ok_or_else(|| "launch requires 'app' (or 'window') target".to_string())?;
            let res = launch_app(target, args, cwd, data_dir)?;
            return serde_json::to_value(res).map_err(|e| e.to_string());
        }

        if op_l == "wait_window" || op_l == "wait" {
            let pat = window
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "wait_window requires 'window' title substring".to_string())?;
            let needle = pat.to_lowercase();
            let start = Instant::now();
            let start_gen = *kill_rx.borrow();
            let deadline = Duration::from_millis(timeout_ms.clamp(200, 60_000));
            loop {
                if *kill_rx.borrow() != start_gen {
                    return Err("wait_window aborted by kill-switch".to_string());
                }
                let wins = list_windows()?;
                if let Some(w) = wins
                    .into_iter()
                    .find(|w| w.title.to_lowercase().contains(&needle))
                {
                    return Ok(serde_json::json!({
                        "op": "wait_window",
                        "hwnd": w.hwnd,
                        "title": w.title,
                        "rect": [w.rect.x, w.rect.y, w.rect.width, w.rect.height],
                    }));
                }
                if start.elapsed() >= deadline {
                    return Err(format!(
                        "wait_window timeout ({}ms) for '{}'",
                        timeout_ms, pat
                    ));
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        }

        let _dpi = ThreadDpiGuard::enter();
        let h_i64 = resolve_hwnd(window, hwnd)?;
        let h = h_i64 as isize as HWND;
        let cur = get_window_rect(h_i64);
        let wr = pick_monitor_work_rect(monitor, cur);

        match op_l.as_str() {
            "focus" => {
                focus_window(h_i64)?;
            }
            "maximize" | "max" => {
                let _ = focus_window(h_i64);
                unsafe {
                    ShowWindow(h, SW_MAXIMIZE);
                }
            }
            "minimize" | "min" => unsafe {
                ShowWindow(h, SW_MINIMIZE);
            },
            "restore" => unsafe {
                ShowWindow(h, SW_RESTORE);
            },
            "close" => unsafe {
                PostMessageW(h, WM_CLOSE, 0 as WPARAM, 0 as LPARAM);
            },
            "snap_left" | "left" => {
                unsafe {
                    ShowWindow(h, SW_RESTORE);
                    MoveWindow(h, wr[0], wr[1], wr[2] / 2, wr[3], 1);
                }
                let _ = focus_window(h_i64);
            }
            "snap_right" | "right" => {
                let half = wr[2] / 2;
                unsafe {
                    ShowWindow(h, SW_RESTORE);
                    MoveWindow(h, wr[0] + half, wr[1], wr[2] - half, wr[3], 1);
                }
                let _ = focus_window(h_i64);
            }
            "snap_top" | "top" => {
                unsafe {
                    ShowWindow(h, SW_RESTORE);
                    MoveWindow(h, wr[0], wr[1], wr[2], wr[3] / 2, 1);
                }
                let _ = focus_window(h_i64);
            }
            "snap_bottom" | "bottom" => {
                let half = wr[3] / 2;
                unsafe {
                    ShowWindow(h, SW_RESTORE);
                    MoveWindow(h, wr[0], wr[1] + half, wr[2], wr[3] - half, 1);
                }
                let _ = focus_window(h_i64);
            }
            "center" => {
                let nw = (wr[2] * 4) / 5;
                let nh = (wr[3] * 4) / 5;
                let nx = wr[0] + (wr[2] - nw) / 2;
                let ny = wr[1] + (wr[3] - nh) / 2;
                unsafe {
                    ShowWindow(h, SW_RESTORE);
                    MoveWindow(h, nx, ny, nw, nh, 1);
                }
                let _ = focus_window(h_i64);
            }
            "move_monitor" => {
                let w = cur[2].clamp(320, wr[2].max(320));
                let hh = cur[3].clamp(240, wr[3].max(240));
                let nx = wr[0] + (wr[2] - w) / 2;
                let ny = wr[1] + (wr[3] - hh) / 2;
                unsafe {
                    ShowWindow(h, SW_RESTORE);
                    MoveWindow(h, nx, ny, w, hh, 1);
                }
                let _ = focus_window(h_i64);
            }
            "move_resize" | "rect" => {
                let r =
                    rect.ok_or_else(|| "move_resize requires rect: [x, y, w, h]".to_string())?;
                unsafe {
                    ShowWindow(h, SW_RESTORE);
                    MoveWindow(h, r[0], r[1], r[2].max(100), r[3].max(80), 1);
                }
                let _ = focus_window(h_i64);
            }
            _ => {
                return Err(format!(
                    "Unknown window_op '{}': expected focus, maximize, minimize, restore, close, snap_left, snap_right, snap_top, snap_bottom, center, move_monitor, move_resize, wait_window, or launch",
                    op
                ));
            }
        }

        Ok(serde_json::json!({
            "op": op_l,
            "hwnd": h_i64,
            "title": get_window_title(h_i64),
            "rect": get_window_rect(h_i64),
        }))
    }
}

#[cfg(windows)]
pub use win::{get_window_rect, get_window_title, resolve_hwnd, virtual_screen_rect, window_op};

#[cfg(not(windows))]
pub fn virtual_screen_rect() -> [i32; 4] {
    [0, 0, 1920, 1080]
}

#[cfg(not(windows))]
pub fn get_window_title(_hwnd: i64) -> String {
    String::new()
}

#[cfg(not(windows))]
pub fn get_window_rect(_hwnd: i64) -> [i32; 4] {
    [0, 0, 0, 0]
}

#[cfg(not(windows))]
pub fn resolve_hwnd(_window: Option<&str>, _hwnd: Option<i64>) -> Result<i64, String> {
    Err("Window resolution is currently supported only on Windows".to_string())
}

#[cfg(not(windows))]
#[allow(clippy::too_many_arguments)]
pub fn window_op(
    op: &str,
    window: Option<&str>,
    _hwnd: Option<i64>,
    _monitor: Option<usize>,
    _rect: Option<[i32; 4]>,
    app: Option<&str>,
    args: &[String],
    cwd: Option<&str>,
    _timeout_ms: u64,
    data_dir: &Path,
    _kill_rx: &watch::Receiver<u64>,
) -> Result<serde_json::Value, String> {
    if op.trim().eq_ignore_ascii_case("launch") {
        let target = app
            .or(window)
            .ok_or_else(|| "launch requires 'app' target".to_string())?;
        let res = launch_app(target, args, cwd, data_dir)?;
        return serde_json::to_value(res).map_err(|e| e.to_string());
    }
    Err("Window operations are currently supported only on Windows".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_launch_targets() {
        assert_eq!(
            validate_launch_target("  notepad.exe  ").unwrap(),
            "notepad.exe"
        );
        assert!(validate_launch_target("   ").is_err());
        assert!(validate_launch_target("calc.exe\nwhoami").is_err());
        assert!(validate_launch_target(r"\\evil-host\share\run.exe").is_err());
        assert!(validate_launch_target("//evil-host/share/run.exe").is_err());
    }

    #[test]
    fn resolves_aliases_from_apps_json() {
        let raw = r#"{
            "obs": "C:\\Program Files\\obs-studio\\bin\\64bit\\obs64.exe",
            "editor": {
                "path": "code",
                "args": ["--new-window"],
                "cwd": "/tmp"
            }
        }"#;

        let obs = resolve_alias_from_json(raw, "OBS", &["--minimize".into()], None).unwrap();
        assert_eq!(
            obs.target,
            r"C:\Program Files\obs-studio\bin\64bit\obs64.exe"
        );
        assert_eq!(obs.args, vec!["--minimize"]);
        assert_eq!(obs.alias.as_deref(), Some("obs"));

        let ed = resolve_alias_from_json(raw, "editor", &[".".into()], None).unwrap();
        assert_eq!(ed.target, "code");
        assert_eq!(ed.args, vec!["--new-window", "."]);
        assert_eq!(ed.cwd.as_deref(), Some("/tmp"));

        assert!(resolve_alias_from_json(raw, "unknown", &[], None).is_none());
    }

    #[test]
    fn classifies_readonly_window_ops() {
        assert!(is_readonly_window_op("wait_window"));
        assert!(is_readonly_window_op("WAIT"));
        assert!(!is_readonly_window_op("launch"));
        assert!(!is_readonly_window_op("snap_left"));
        assert!(!is_readonly_window_op("close"));
    }
}
