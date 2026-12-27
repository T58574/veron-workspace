//! Native Win32 input automation (SendInput with scancodes + Unicode text),
//! window enumeration/focus, coordinate mapping, and global kill-switch hotkey.

use super::CaptureMeta;
#[cfg(not(windows))]
use super::{ControlManager, WindowInfo};
#[cfg(not(windows))]
use std::sync::Arc;
#[cfg(not(windows))]
use tokio::sync::watch;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

impl MouseButton {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "left" | "l" => Ok(Self::Left),
            "right" | "r" => Ok(Self::Right),
            "middle" | "m" => Ok(Self::Middle),
            other => Err(format!("Unsupported mouse button '{}'", other)),
        }
    }
}

/// Maps requested coordinates in `screen`, `capture`, or `normalized` space into
/// physical virtual-desktop coordinates clamped within `vbounds`.
pub fn resolve_coords_math(
    x: f64,
    y: f64,
    coord_space: &str,
    last_capture: Option<&CaptureMeta>,
    vbounds: (i32, i32, i32, i32),
) -> Result<(i32, i32), String> {
    if !x.is_finite() || !y.is_finite() {
        return Err("Coordinates must be finite numbers".to_string());
    }
    let (vx, vy, vw, vh) = vbounds;
    let max_x = vx + vw.max(1) - 1;
    let max_y = vy + vh.max(1) - 1;

    let (px, py) = match coord_space.trim().to_ascii_lowercase().as_str() {
        "normalized" | "norm" => {
            let cx = x.clamp(0.0, 1.0);
            let cy = y.clamp(0.0, 1.0);
            if let Some(meta) = last_capture {
                let sw = meta.source_width.max(1) as f64;
                let sh = meta.source_height.max(1) as f64;
                (
                    meta.origin_x as f64 + cx * (sw - 1.0),
                    meta.origin_y as f64 + cy * (sh - 1.0),
                )
            } else {
                (
                    vx as f64 + cx * (vw.max(1) - 1) as f64,
                    vy as f64 + cy * (vh.max(1) - 1) as f64,
                )
            }
        }
        "capture" => {
            let meta = last_capture.ok_or_else(|| {
                "coord_space='capture' requires a prior screenshot; call pc_screenshot first or pass coord_space='screen'".to_string()
            })?;
            let sx = meta.source_width.max(1) as f64 / meta.width.max(1) as f64;
            let sy = meta.source_height.max(1) as f64 / meta.height.max(1) as f64;
            (meta.origin_x as f64 + x * sx, meta.origin_y as f64 + y * sy)
        }
        "" | "screen" | "virtual" => (x, y),
        other => {
            return Err(format!(
                "Unsupported coord_space '{}': expected 'capture', 'normalized', or 'screen'",
                other
            ));
        }
    };

    Ok((
        (px.round() as i32).clamp(vx, max_x),
        (py.round() as i32).clamp(vy, max_y),
    ))
}

/// Converts a single key name to a Windows virtual-key code and whether it needs `KEYEVENTF_EXTENDEDKEY`.
pub fn parse_key_name(raw: &str) -> Result<(u16, bool), String> {
    let key = raw.trim().to_ascii_lowercase();
    if key.is_empty() {
        return Err("Key name must not be empty".to_string());
    }
    let code = match key.as_str() {
        "ctrl" | "control" | "lctrl" => (0xA2, false),
        "rctrl" | "rcontrol" => (0xA3, true),
        "shift" | "lshift" => (0xA0, false),
        "rshift" => (0xA1, false),
        "alt" | "menu" | "lalt" => (0xA4, false),
        "ralt" | "altgr" => (0xA5, true),
        "win" | "meta" | "super" | "lwin" => (0x5B, true),
        "rwin" => (0x5C, true),
        "enter" | "return" => (0x0D, false),
        "tab" => (0x09, false),
        "esc" | "escape" => (0x1B, false),
        "space" | " " => (0x20, false),
        "backspace" | "bs" => (0x08, false),
        "delete" | "del" => (0x2E, true),
        "insert" | "ins" => (0x2D, true),
        "home" => (0x24, true),
        "end" => (0x23, true),
        "pageup" | "pgup" => (0x21, true),
        "pagedown" | "pgdn" => (0x22, true),
        "left" | "arrowleft" => (0x25, true),
        "up" | "arrowup" => (0x26, true),
        "right" | "arrowright" => (0x27, true),
        "down" | "arrowdown" => (0x28, true),
        "pause" | "break" => (0x13, false),
        "printscreen" | "prtsc" | "snapshot" => (0x2C, true),
        "capslock" => (0x14, false),
        "numlock" => (0x90, true),
        "scrolllock" => (0x91, false),
        "f1" => (0x70, false),
        "f2" => (0x71, false),
        "f3" => (0x72, false),
        "f4" => (0x73, false),
        "f5" => (0x74, false),
        "f6" => (0x75, false),
        "f7" => (0x76, false),
        "f8" => (0x77, false),
        "f9" => (0x78, false),
        "f10" => (0x79, false),
        "f11" => (0x7A, false),
        "f12" => (0x7B, false),
        "-" | "minus" => (0xBD, false),
        "=" | "equal" | "plus" => (0xBB, false),
        "[" | "bracketleft" => (0xDB, false),
        "]" | "bracketright" => (0xDD, false),
        ";" | "semicolon" => (0xBA, false),
        "'" | "quote" => (0xDE, false),
        "," | "comma" => (0xBC, false),
        "." | "period" => (0xBE, false),
        "/" | "slash" => (0xBF, false),
        "\\" | "backslash" => (0xDC, false),
        "`" | "backquote" | "grave" => (0xC0, false),
        other if other.len() == 1 => {
            let b = other.as_bytes()[0];
            if b.is_ascii_lowercase() {
                (b.to_ascii_uppercase() as u16, false)
            } else if b.is_ascii_digit() {
                (b as u16, false)
            } else {
                return Err(format!("Unsupported key '{}'", raw));
            }
        }
        _ => return Err(format!("Unsupported key '{}'", raw)),
    };
    Ok(code)
}

/// Parses a global hotkey spec such as `"Ctrl+Shift+Pause"` into `(modifiers, vk)`.
/// Modifier bitflags match Win32 `MOD_ALT=1`, `MOD_CONTROL=2`, `MOD_SHIFT=4`, `MOD_WIN=8`.
pub fn parse_hotkey_spec(spec: &str) -> Result<(u32, u32), String> {
    let parts: Vec<&str> = spec
        .split('+')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        return Err("Hotkey cannot be empty".to_string());
    }
    let mut mods = 0u32;
    let mut vk: Option<u32> = None;
    for part in parts {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods |= 0x0002,
            "alt" | "menu" => mods |= 0x0001,
            "shift" => mods |= 0x0004,
            "win" | "meta" | "super" => mods |= 0x0008,
            _ => {
                if vk.is_some() {
                    return Err(format!("Multiple main keys in hotkey '{}'", spec));
                }
                let (code, _) = parse_key_name(part)?;
                vk = Some(code as u32);
            }
        }
    }
    let final_vk =
        vk.ok_or_else(|| format!("Hotkey '{}' must include a non-modifier key", spec))?;
    if mods == 0 {
        return Err("Global kill-switch hotkey must include at least one modifier (Ctrl, Alt, Shift, or Win)".to_string());
    }
    Ok((mods, final_vk))
}

#[cfg(windows)]
mod win {
    use super::{parse_hotkey_spec, parse_key_name, resolve_coords_math, MouseButton};
    use crate::control::{CaptureMeta, ControlManager, WindowInfo, WindowRect};
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;
    use std::sync::Arc;
    use std::time::Duration;
    use tokio::sync::watch;
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Dwm::{
        DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
    };
    use windows_sys::Win32::System::Threading::{
        AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::HiDpi::{
        SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT,
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MapVirtualKeyW, RegisterHotKey, SendInput, UnregisterHotKey, INPUT, INPUT_0,
        INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
        KEYEVENTF_SCANCODE, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, MOD_NOREPEAT, MOUSEEVENTF_ABSOLUTE,
        MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
        MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
        MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, VK_LCONTROL, VK_LMENU, VK_LSHIFT,
        VK_LWIN, VK_RCONTROL, VK_RETURN, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_TAB,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetSystemMetrics, GetWindowLongW, GetWindowRect,
        GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow,
        IsWindowVisible, PeekMessageW, SetForegroundWindow, ShowWindow, GWL_EXSTYLE, MSG,
        PM_REMOVE, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
        SW_RESTORE, WM_HOTKEY, WM_QUIT, WS_EX_TOOLWINDOW,
    };

    const HOTKEY_ID: i32 = 0x564E;
    const WHEEL_DELTA: i32 = 120;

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

    pub fn virtual_bounds() -> (i32, i32, i32, i32) {
        unsafe {
            (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1),
                GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1),
            )
        }
    }

    pub fn resolve_coords(
        x: f64,
        y: f64,
        coord_space: &str,
        last_capture: Option<&CaptureMeta>,
    ) -> Result<(i32, i32), String> {
        let _dpi = ThreadDpiGuard::enter();
        resolve_coords_math(x, y, coord_space, last_capture, virtual_bounds())
    }

    fn send_inputs(inputs: &[INPUT]) -> Result<(), String> {
        if inputs.is_empty() {
            return Ok(());
        }
        let sent = unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<INPUT>() as i32,
            )
        };
        if sent as usize != inputs.len() {
            return Err(format!(
                "SendInput delivered {}/{} events (blocked by UIPI, UAC, or secure desktop)",
                sent,
                inputs.len()
            ));
        }
        Ok(())
    }

    fn mouse_move_input(px: i32, py: i32, vbounds: (i32, i32, i32, i32)) -> INPUT {
        let (vx, vy, vw, vh) = vbounds;
        let dx = if vw > 1 {
            (((px - vx) as f64) * 65535.0 / ((vw - 1) as f64)).round() as i32
        } else {
            0
        };
        let dy = if vh > 1 {
            (((py - vy) as f64) * 65535.0 / ((vh - 1) as f64)).round() as i32
        } else {
            0
        };
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: dx.clamp(0, 65535),
                    dy: dy.clamp(0, 65535),
                    mouseData: 0,
                    dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    fn mouse_flag_input(flags: u32, data: i32) -> INPUT {
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: data as u32,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    fn button_flags(button: MouseButton) -> (u32, u32) {
        match button {
            MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
            MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        }
    }

    fn key_scan_input(vk: u16, extended: bool, up: bool) -> INPUT {
        let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
        let mut flags = KEYEVENTF_SCANCODE;
        if extended {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if up {
            flags |= KEYEVENTF_KEYUP;
        }
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: if scan == 0 { vk } else { 0 },
                    wScan: scan,
                    dwFlags: if scan == 0 {
                        if up {
                            KEYEVENTF_KEYUP
                        } else {
                            0
                        }
                    } else {
                        flags
                    },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    fn unicode_input(unit: u16, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: unit,
                    dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    pub fn mouse_move(px: i32, py: i32) -> Result<(), String> {
        let _dpi = ThreadDpiGuard::enter();
        let vb = virtual_bounds();
        send_inputs(&[mouse_move_input(px, py, vb)])
    }

    pub fn mouse_click(px: i32, py: i32, button: MouseButton, double: bool) -> Result<(), String> {
        mouse_click_with_mods(px, py, button, double, &[])
    }

    pub fn mouse_click_with_mods(
        px: i32,
        py: i32,
        button: MouseButton,
        double: bool,
        mods: &[String],
    ) -> Result<(), String> {
        let parsed_mods: Vec<(u16, bool)> = mods
            .iter()
            .filter(|m| !m.trim().is_empty())
            .map(|m| parse_key_name(m))
            .collect::<Result<_, _>>()?;
        let _dpi = ThreadDpiGuard::enter();
        let vb = virtual_bounds();
        let (down, up) = button_flags(button);
        let mut inputs = Vec::with_capacity(parsed_mods.len() * 2 + if double { 5 } else { 3 });
        for &(vk, ext) in &parsed_mods {
            inputs.push(key_scan_input(vk, ext, false));
        }
        inputs.push(mouse_move_input(px, py, vb));
        inputs.push(mouse_flag_input(down, 0));
        inputs.push(mouse_flag_input(up, 0));
        if double {
            inputs.push(mouse_flag_input(down, 0));
            inputs.push(mouse_flag_input(up, 0));
        }
        for &(vk, ext) in parsed_mods.iter().rev() {
            inputs.push(key_scan_input(vk, ext, true));
        }
        send_inputs(&inputs)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn mouse_drag(
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        button: MouseButton,
        steps: u32,
        duration_ms: u64,
        kill_rx: &watch::Receiver<u64>,
    ) -> Result<(), String> {
        let _dpi = ThreadDpiGuard::enter();
        let vb = virtual_bounds();
        let start_gen = *kill_rx.borrow();
        let (down, up) = button_flags(button);
        let n_steps = steps.clamp(2, 60);
        let step_delay = Duration::from_millis((duration_ms.clamp(0, 5000)) / n_steps as u64);

        send_inputs(&[mouse_move_input(x1, y1, vb), mouse_flag_input(down, 0)])?;
        let mut result = Ok(());
        for i in 1..=n_steps {
            if *kill_rx.borrow() != start_gen {
                result = Err("Drag aborted by kill-switch".to_string());
                break;
            }
            let t = i as f64 / n_steps as f64;
            let cx = (x1 as f64 + (x2 - x1) as f64 * t).round() as i32;
            let cy = (y1 as f64 + (y2 - y1) as f64 * t).round() as i32;
            if let Err(err) = send_inputs(&[mouse_move_input(cx, cy, vb)]) {
                result = Err(err);
                break;
            }
            if !step_delay.is_zero() {
                std::thread::sleep(step_delay);
            }
        }
        let _ = send_inputs(&[mouse_flag_input(up, 0)]);
        result
    }

    pub fn mouse_scroll(
        px: Option<i32>,
        py: Option<i32>,
        delta_x: i32,
        delta_y: i32,
    ) -> Result<(), String> {
        let _dpi = ThreadDpiGuard::enter();
        let mut inputs = Vec::new();
        if let (Some(x), Some(y)) = (px, py) {
            inputs.push(mouse_move_input(x, y, virtual_bounds()));
        }
        if delta_y != 0 {
            inputs.push(mouse_flag_input(
                MOUSEEVENTF_WHEEL,
                delta_y.clamp(-20, 20) * WHEEL_DELTA,
            ));
        }
        if delta_x != 0 {
            inputs.push(mouse_flag_input(
                MOUSEEVENTF_HWHEEL,
                delta_x.clamp(-20, 20) * WHEEL_DELTA,
            ));
        }
        send_inputs(&inputs)
    }

    pub fn type_text(text: &str, kill_rx: &watch::Receiver<u64>) -> Result<usize, String> {
        let start_gen = *kill_rx.borrow();
        let mut count = 0usize;
        let mut batch = Vec::with_capacity(64);
        let mut chars = text.chars().peekable();

        while let Some(ch) = chars.next() {
            if *kill_rx.borrow() != start_gen {
                return Err("Typing aborted by kill-switch".to_string());
            }
            match ch {
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    batch.push(key_scan_input(VK_RETURN, false, false));
                    batch.push(key_scan_input(VK_RETURN, false, true));
                }
                '\n' => {
                    batch.push(key_scan_input(VK_RETURN, false, false));
                    batch.push(key_scan_input(VK_RETURN, false, true));
                }
                '\t' => {
                    batch.push(key_scan_input(VK_TAB, false, false));
                    batch.push(key_scan_input(VK_TAB, false, true));
                }
                other => {
                    let mut buf = [0u16; 2];
                    for unit in other.encode_utf16(&mut buf) {
                        batch.push(unicode_input(*unit, false));
                        batch.push(unicode_input(*unit, true));
                    }
                }
            }
            count += 1;
            if batch.len() >= 64 {
                send_inputs(&batch)?;
                batch.clear();
            }
        }
        if !batch.is_empty() {
            send_inputs(&batch)?;
        }
        Ok(count)
    }

    pub fn send_hotkey(
        keys: &[String],
        hold_ms: u64,
        kill_rx: &watch::Receiver<u64>,
    ) -> Result<(), String> {
        if keys.is_empty() {
            return Err("At least one key is required".to_string());
        }
        let start_gen = *kill_rx.borrow();
        let parsed: Vec<(u16, bool)> = keys
            .iter()
            .map(|k| parse_key_name(k))
            .collect::<Result<_, _>>()?;

        let mut pressed = Vec::with_capacity(parsed.len());
        let mut err_out: Option<String> = None;

        for &(vk, ext) in &parsed {
            if *kill_rx.borrow() != start_gen {
                err_out = Some("Key press aborted by kill-switch".to_string());
                break;
            }
            if let Err(err) = send_inputs(&[key_scan_input(vk, ext, false)]) {
                err_out = Some(err);
                break;
            }
            pressed.push((vk, ext));
        }

        if err_out.is_none() && hold_ms > 0 {
            let mut remaining = hold_ms.min(5000);
            while remaining > 0 {
                if *kill_rx.borrow() != start_gen {
                    err_out = Some("Key hold aborted by kill-switch".to_string());
                    break;
                }
                let slice = remaining.min(25);
                std::thread::sleep(Duration::from_millis(slice));
                remaining -= slice;
            }
        }

        let releases: Vec<INPUT> = pressed
            .iter()
            .rev()
            .map(|&(vk, ext)| key_scan_input(vk, ext, true))
            .collect();
        let _ = send_inputs(&releases);

        match err_out {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }

    pub fn release_all_inputs() {
        let mut inputs = Vec::with_capacity(12);
        for (vk, ext) in [
            (VK_LSHIFT, false),
            (VK_RSHIFT, false),
            (VK_LCONTROL, false),
            (VK_RCONTROL, true),
            (VK_LMENU, false),
            (VK_RMENU, true),
            (VK_LWIN, true),
            (VK_RWIN, true),
        ] {
            inputs.push(key_scan_input(vk, ext, true));
        }
        inputs.push(mouse_flag_input(MOUSEEVENTF_LEFTUP, 0));
        inputs.push(mouse_flag_input(MOUSEEVENTF_RIGHTUP, 0));
        inputs.push(mouse_flag_input(MOUSEEVENTF_MIDDLEUP, 0));
        unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<INPUT>() as i32,
            );
        }
    }

    fn process_basename(pid: u32) -> String {
        if pid == 0 {
            return String::new();
        }
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return String::new();
            }
            let mut buf = vec![0u16; 512];
            let mut size = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size);
            CloseHandle(handle);
            if ok == 0 || size == 0 {
                return String::new();
            }
            let full = String::from_utf16_lossy(&buf[..size as usize]);
            full.rsplit(['\\', '/']).next().unwrap_or(&full).to_string()
        }
    }

    struct WinEnumCtx {
        foreground: HWND,
        items: Vec<WindowInfo>,
    }

    unsafe extern "system" fn enum_windows_cb(hwnd: HWND, data: LPARAM) -> BOOL {
        let ctx = &mut *(data as *mut WinEnumCtx);
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & WS_EX_TOOLWINDOW) != 0 {
            return 1;
        }
        let mut cloaked: u32 = 0;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            &mut cloaked as *mut u32 as *mut c_void,
            size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return 1;
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return 1;
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if copied <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&buf[..copied as usize])
            .trim()
            .to_string();
        if title.is_empty() {
            return 1;
        }
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            &mut rect as *mut RECT as *mut c_void,
            size_of::<RECT>() as u32,
        );
        if hr != 0 {
            let _ = GetWindowRect(hwnd, &mut rect);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let is_minimized = IsIconic(hwnd) != 0;
        ctx.items.push(WindowInfo {
            hwnd: hwnd as isize as i64,
            title,
            process_name: process_basename(pid),
            pid,
            rect: WindowRect {
                x: rect.left,
                y: rect.top,
                width: (rect.right - rect.left).max(0),
                height: (rect.bottom - rect.top).max(0),
            },
            is_foreground: hwnd == ctx.foreground,
            is_minimized,
        });
        1
    }

    pub fn list_windows() -> Result<Vec<WindowInfo>, String> {
        let _dpi = ThreadDpiGuard::enter();
        let mut ctx = WinEnumCtx {
            foreground: unsafe { GetForegroundWindow() },
            items: Vec::new(),
        };
        unsafe {
            EnumWindows(Some(enum_windows_cb), &mut ctx as *mut WinEnumCtx as LPARAM);
        }
        Ok(ctx.items)
    }

    pub fn focus_window(hwnd_raw: i64) -> Result<(), String> {
        let hwnd = hwnd_raw as isize as HWND;
        if hwnd.is_null() || unsafe { IsWindow(hwnd) } == 0 {
            return Err("Invalid or closed window handle".to_string());
        }
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            if SetForegroundWindow(hwnd) != 0 {
                return Ok(());
            }
            // Retry briefly with AttachThreadInput when Windows foreground lock blocks direct activation.
            let fg = GetForegroundWindow();
            let fg_tid = if fg.is_null() {
                0
            } else {
                GetWindowThreadProcessId(fg, ptr::null_mut())
            };
            let cur_tid = GetCurrentThreadId();
            let attached =
                fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
            let ok = SetForegroundWindow(hwnd) != 0;
            if attached {
                AttachThreadInput(cur_tid, fg_tid, 0);
            }
            if ok {
                Ok(())
            } else {
                Err("Windows refused to bring window to the foreground".to_string())
            }
        }
    }

    pub fn spawn_hotkey_thread(control: Arc<ControlManager>) {
        let _ = std::thread::Builder::new()
            .name("veron-control-hotkey".to_string())
            .spawn(move || {
                let mut rx = control.subscribe_hotkey();
                let mut active_spec: Option<String> = None;
                let mut registered = false;

                loop {
                    let desired = rx.borrow_and_update().clone();
                    if desired != active_spec {
                        if registered {
                            unsafe {
                                UnregisterHotKey(ptr::null_mut(), HOTKEY_ID);
                            }
                            registered = false;
                        }
                        active_spec = desired.clone();
                        match desired.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                            None => control.set_hotkey_status(false, None),
                            Some(spec) => match parse_hotkey_spec(spec) {
                                Ok((mods, vk)) => {
                                    let ok = unsafe {
                                        RegisterHotKey(
                                            ptr::null_mut(),
                                            HOTKEY_ID,
                                            mods | MOD_NOREPEAT,
                                            vk,
                                        )
                                    } != 0;
                                    if ok {
                                        registered = true;
                                        control.set_hotkey_status(true, None);
                                        tracing::info!(hotkey = %spec, "Registered global agent kill-switch hotkey");
                                    } else {
                                        let msg = format!("Failed to register global hotkey '{}'", spec);
                                        control.set_hotkey_status(false, Some(msg.clone()));
                                        tracing::warn!("{}", msg);
                                    }
                                }
                                Err(err) => {
                                    control.set_hotkey_status(false, Some(err));
                                }
                            },
                        }
                    }

                    unsafe {
                        let mut msg: MSG = std::mem::zeroed();
                        while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                            if msg.message == WM_HOTKEY && msg.wParam as i32 == HOTKEY_ID {
                                control.trigger_kill_switch("global_hotkey");
                            } else if msg.message == WM_QUIT {
                                if registered {
                                    UnregisterHotKey(ptr::null_mut(), HOTKEY_ID);
                                }
                                return;
                            }
                        }
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            });
    }
}

#[cfg(windows)]
pub use win::{
    focus_window, list_windows, mouse_click, mouse_click_with_mods, mouse_drag, mouse_move,
    mouse_scroll, release_all_inputs, resolve_coords, send_hotkey, spawn_hotkey_thread, type_text,
};

#[cfg(not(windows))]
pub fn resolve_coords(
    x: f64,
    y: f64,
    coord_space: &str,
    last_capture: Option<&CaptureMeta>,
) -> Result<(i32, i32), String> {
    resolve_coords_math(x, y, coord_space, last_capture, (0, 0, 1920, 1080))
}

#[cfg(not(windows))]
pub fn mouse_move(_px: i32, _py: i32) -> Result<(), String> {
    Err("Input automation is currently supported only on Windows".to_string())
}

#[cfg(not(windows))]
pub fn mouse_click(_px: i32, _py: i32, _button: MouseButton, _double: bool) -> Result<(), String> {
    Err("Input automation is currently supported only on Windows".to_string())
}

#[cfg(not(windows))]
pub fn mouse_click_with_mods(
    _px: i32,
    _py: i32,
    _button: MouseButton,
    _double: bool,
    _mods: &[String],
) -> Result<(), String> {
    Err("Input automation is currently supported only on Windows".to_string())
}

#[cfg(not(windows))]
#[allow(clippy::too_many_arguments)]
pub fn mouse_drag(
    _x1: i32,
    _y1: i32,
    _x2: i32,
    _y2: i32,
    _button: MouseButton,
    _steps: u32,
    _duration_ms: u64,
    _kill_rx: &watch::Receiver<u64>,
) -> Result<(), String> {
    Err("Input automation is currently supported only on Windows".to_string())
}

#[cfg(not(windows))]
pub fn mouse_scroll(
    _px: Option<i32>,
    _py: Option<i32>,
    _delta_x: i32,
    _delta_y: i32,
) -> Result<(), String> {
    Err("Input automation is currently supported only on Windows".to_string())
}

#[cfg(not(windows))]
pub fn type_text(_text: &str, _kill_rx: &watch::Receiver<u64>) -> Result<usize, String> {
    Err("Input automation is currently supported only on Windows".to_string())
}

#[cfg(not(windows))]
pub fn send_hotkey(
    _keys: &[String],
    _hold_ms: u64,
    _kill_rx: &watch::Receiver<u64>,
) -> Result<(), String> {
    Err("Input automation is currently supported only on Windows".to_string())
}

#[cfg(not(windows))]
pub fn release_all_inputs() {}

#[cfg(not(windows))]
pub fn list_windows() -> Result<Vec<WindowInfo>, String> {
    Err("Window listing is currently supported only on Windows".to_string())
}

#[cfg(not(windows))]
pub fn focus_window(_hwnd: i64) -> Result<(), String> {
    Err("Window focus is currently supported only on Windows".to_string())
}

#[cfg(not(windows))]
pub fn spawn_hotkey_thread(control: Arc<ControlManager>) {
    control.set_hotkey_status(false, Some("Global hotkey requires Windows".to_string()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_coords_spaces() {
        let meta = CaptureMeta {
            monitor_id: "monitor-0".to_string(),
            origin_x: 1920,
            origin_y: 0,
            source_width: 2560,
            source_height: 1440,
            width: 1280,
            height: 720,
            scale_factor: 1.25,
            active_window: None,
            timestamp_ms: 0,
        };
        let vb = (0, 0, 4480, 1440);
        assert_eq!(
            resolve_coords_math(640.0, 360.0, "capture", Some(&meta), vb).unwrap(),
            (3200, 720)
        );
        assert_eq!(
            resolve_coords_math(0.5, 0.5, "normalized", Some(&meta), vb).unwrap(),
            (3200, 720)
        );
        assert_eq!(
            resolve_coords_math(99999.0, -50.0, "screen", Some(&meta), vb).unwrap(),
            (4479, 0)
        );
        assert!(resolve_coords_math(10.0, 10.0, "capture", None, vb).is_err());
    }

    #[test]
    fn test_parse_hotkey_spec() {
        assert_eq!(
            parse_hotkey_spec("Ctrl+Shift+Pause").unwrap(),
            (0x0006, 0x13)
        );
        assert_eq!(
            parse_hotkey_spec("Ctrl+Alt+K").unwrap(),
            (0x0003, b'K' as u32)
        );
        assert!(parse_hotkey_spec("Pause").is_err());
        assert!(parse_hotkey_spec("Ctrl+Shift").is_err());
    }

    #[test]
    fn test_parse_key_name() {
        assert_eq!(parse_key_name("enter").unwrap(), (0x0D, false));
        assert_eq!(parse_key_name("ArrowUp").unwrap(), (0x26, true));
        assert_eq!(parse_key_name("a").unwrap(), (b'A' as u16, false));
        assert!(parse_key_name("unknown_key").is_err());
    }
}
