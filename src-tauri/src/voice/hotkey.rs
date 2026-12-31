//! Configurable global Push-to-Talk hotkey listener using Win32 `WH_KEYBOARD_LL`.
//!
//! Supports both single keys (`RightCtrl`, `RightAlt`, `F8`, `Pause`, etc.) and
//! modifier combos (`Ctrl+Space`, `Alt+V`, `Ctrl+Shift+Space`). Always ignores
//! injected events (`LLKHF_INJECTED`) so Veron's own `SendInput` never loops.

use parking_lot::Mutex;
use std::sync::mpsc::SyncSender;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PttEvent {
    Pressed,
    Released,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedPttHotkey {
    pub require_ctrl: bool,
    pub require_alt: bool,
    pub require_shift: bool,
    pub require_win: bool,
    pub trigger_vk: u32,
}

pub fn parse_ptt_hotkey(spec: &str) -> Result<ParsedPttHotkey, String> {
    let parts: Vec<&str> = spec
        .split('+')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        return Err("Voice hotkey cannot be empty".to_string());
    }

    let mut require_ctrl = false;
    let mut require_alt = false;
    let mut require_shift = false;
    let mut require_win = false;
    let mut trigger_vk: Option<u32> = None;

    // Single standalone modifier key support (e.g., "RightCtrl", "RightAlt").
    if parts.len() == 1 {
        let lower = parts[0].to_ascii_lowercase();
        let standalone_vk = match lower.as_str() {
            "rightctrl" | "rctrl" | "rcontrol" => Some(0xA3),
            "leftctrl" | "lctrl" | "lcontrol" => Some(0xA2),
            "rightalt" | "ralt" | "altgr" => Some(0xA5),
            "leftalt" | "lalt" => Some(0xA4),
            "rightshift" | "rshift" => Some(0xA1),
            "leftshift" | "lshift" => Some(0xA0),
            _ => None,
        };
        if let Some(vk) = standalone_vk {
            return Ok(ParsedPttHotkey {
                require_ctrl: false,
                require_alt: false,
                require_shift: false,
                require_win: false,
                trigger_vk: vk,
            });
        }
    }

    for part in parts {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => require_ctrl = true,
            "alt" | "menu" => require_alt = true,
            "shift" => require_shift = true,
            "win" | "meta" | "super" => require_win = true,
            _ => {
                if trigger_vk.is_some() {
                    return Err(format!("Multiple main keys in voice hotkey '{}'", spec));
                }
                let (vk, _) = crate::control::input::parse_key_name(part)?;
                trigger_vk = Some(vk as u32);
            }
        }
    }

    let vk =
        trigger_vk.ok_or_else(|| format!("Voice hotkey '{}' must include a trigger key", spec))?;
    Ok(ParsedPttHotkey {
        require_ctrl,
        require_alt,
        require_shift,
        require_win,
        trigger_vk: vk,
    })
}

#[derive(Default)]
pub struct HotkeyStatus {
    pub registered: bool,
    pub error: Option<String>,
}

pub struct PttHotkeyHandle {
    desired: Arc<Mutex<Option<ParsedPttHotkey>>>,
    status: Arc<Mutex<HotkeyStatus>>,
}

impl PttHotkeyHandle {
    pub fn update_spec(&self, spec: Option<&str>) {
        match spec.map(str::trim).filter(|s| !s.is_empty()) {
            None => {
                *self.desired.lock() = None;
                *self.status.lock() = HotkeyStatus {
                    registered: false,
                    error: None,
                };
            }
            Some(raw) => match parse_ptt_hotkey(raw) {
                Ok(parsed) => {
                    *self.desired.lock() = Some(parsed);
                    #[cfg(windows)]
                    {
                        let mut st = self.status.lock();
                        st.error = None;
                    }
                    #[cfg(not(windows))]
                    {
                        *self.status.lock() = HotkeyStatus {
                            registered: false,
                            error: Some(
                                "Global push-to-talk hotkey is only supported on Windows".into(),
                            ),
                        };
                    }
                }
                Err(err) => {
                    *self.desired.lock() = None;
                    *self.status.lock() = HotkeyStatus {
                        registered: false,
                        error: Some(err),
                    };
                }
            },
        }
    }

    pub fn status(&self) -> (bool, Option<String>) {
        let st = self.status.lock();
        (st.registered, st.error.clone())
    }

    pub fn current_modifiers(&self) -> (bool, bool, bool, bool) {
        if let Some(hk) = self.desired.lock().as_ref() {
            (
                hk.require_ctrl,
                hk.require_alt,
                hk.require_shift,
                hk.require_win,
            )
        } else {
            (false, false, false, false)
        }
    }
}

pub fn spawn_ptt_hotkey(
    initial_spec: Option<&str>,
    tx: SyncSender<PttEvent>,
) -> Arc<PttHotkeyHandle> {
    let desired = Arc::new(Mutex::new(None));
    let status = Arc::new(Mutex::new(HotkeyStatus::default()));
    let handle = Arc::new(PttHotkeyHandle {
        desired: desired.clone(),
        status: status.clone(),
    });
    handle.update_spec(initial_spec);

    #[cfg(windows)]
    win::spawn_hook_thread(desired, status, tx);

    #[cfg(not(windows))]
    let _ = tx;

    handle
}

#[cfg(windows)]
mod win {
    use super::{HotkeyStatus, ParsedPttHotkey, PttEvent};
    use parking_lot::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::SyncSender;
    use std::sync::{Arc, OnceLock};
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
        UnhookWindowsHookEx, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL, WM_KEYDOWN,
        WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    struct HookCtx {
        desired: Arc<Mutex<Option<ParsedPttHotkey>>>,
        tx: SyncSender<PttEvent>,
        active: AtomicBool,
        ctrl_down: AtomicBool,
        alt_down: AtomicBool,
        shift_down: AtomicBool,
        win_down: AtomicBool,
    }

    static HOOK_CTX: OnceLock<HookCtx> = OnceLock::new();

    fn is_ctrl_vk(vk: u32) -> bool {
        matches!(vk, 0x11 | 0xA2 | 0xA3)
    }
    fn is_alt_vk(vk: u32) -> bool {
        matches!(vk, 0x12 | 0xA4 | 0xA5)
    }
    fn is_shift_vk(vk: u32) -> bool {
        matches!(vk, 0x10 | 0xA0 | 0xA1)
    }
    fn is_win_vk(vk: u32) -> bool {
        matches!(vk, 0x5B | 0x5C)
    }

    unsafe extern "system" fn ll_keyboard_proc(
        n_code: i32,
        w_param: WPARAM,
        l_param: LPARAM,
    ) -> LRESULT {
        if n_code >= 0 {
            if let Some(ctx) = HOOK_CTX.get() {
                let kb = &*(l_param as *const KBDLLHOOKSTRUCT);
                // Ignore synthetic input (including Veron's own SendInput) to prevent loops.
                if (kb.flags & LLKHF_INJECTED) != 0 {
                    return CallNextHookEx(std::ptr::null_mut(), n_code, w_param, l_param);
                }

                let vk = kb.vkCode;
                let msg = w_param as u32;
                let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

                if is_down {
                    if is_ctrl_vk(vk) {
                        ctx.ctrl_down.store(true, Ordering::Relaxed);
                    } else if is_alt_vk(vk) {
                        ctx.alt_down.store(true, Ordering::Relaxed);
                    } else if is_shift_vk(vk) {
                        ctx.shift_down.store(true, Ordering::Relaxed);
                    } else if is_win_vk(vk) {
                        ctx.win_down.store(true, Ordering::Relaxed);
                    }
                } else if is_up {
                    if is_ctrl_vk(vk) {
                        ctx.ctrl_down.store(false, Ordering::Relaxed);
                    } else if is_alt_vk(vk) {
                        ctx.alt_down.store(false, Ordering::Relaxed);
                    } else if is_shift_vk(vk) {
                        ctx.shift_down.store(false, Ordering::Relaxed);
                    } else if is_win_vk(vk) {
                        ctx.win_down.store(false, Ordering::Relaxed);
                    }
                }

                let desired_opt = ctx.desired.lock().clone();
                if let Some(hk) = desired_opt {
                    let mods_ok = (!hk.require_ctrl || ctx.ctrl_down.load(Ordering::Relaxed))
                        && (!hk.require_alt || ctx.alt_down.load(Ordering::Relaxed))
                        && (!hk.require_shift || ctx.shift_down.load(Ordering::Relaxed))
                        && (!hk.require_win || ctx.win_down.load(Ordering::Relaxed));

                    let is_trigger = vk == hk.trigger_vk;
                    let is_active = ctx.active.load(Ordering::Relaxed);

                    if is_down && is_trigger && mods_ok {
                        if !is_active {
                            ctx.active.store(true, Ordering::Relaxed);
                            let _ = ctx.tx.try_send(PttEvent::Pressed);
                        }
                        return 1; // Swallow trigger & repeats while dictating
                    }

                    if is_active && (is_up && (is_trigger || !mods_ok)) {
                        ctx.active.store(false, Ordering::Relaxed);
                        let _ = ctx.tx.try_send(PttEvent::Released);
                        if is_trigger {
                            return 1;
                        }
                    }
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), n_code, w_param, l_param)
    }

    pub fn spawn_hook_thread(
        desired: Arc<Mutex<Option<ParsedPttHotkey>>>,
        status: Arc<Mutex<HotkeyStatus>>,
        tx: SyncSender<PttEvent>,
    ) {
        let _ = HOOK_CTX.set(HookCtx {
            desired,
            tx,
            active: AtomicBool::new(false),
            ctrl_down: AtomicBool::new(false),
            alt_down: AtomicBool::new(false),
            shift_down: AtomicBool::new(false),
            win_down: AtomicBool::new(false),
        });

        let _ = std::thread::Builder::new()
            .name("veron-voice-hotkey".to_string())
            .spawn(move || unsafe {
                let hook = SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(ll_keyboard_proc),
                    std::ptr::null_mut(),
                    0,
                );
                if hook.is_null() {
                    *status.lock() = HotkeyStatus {
                        registered: false,
                        error: Some("Failed to install Win32 low-level keyboard hook".to_string()),
                    };
                    return;
                }
                {
                    let mut st = status.lock();
                    st.registered = true;
                    st.error = None;
                }

                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                UnhookWindowsHookEx(hook);
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_single_and_combo_ptt_hotkeys() {
        let rctrl = parse_ptt_hotkey("RightCtrl").expect("RightCtrl");
        assert_eq!(rctrl.trigger_vk, 0xA3);
        assert!(!rctrl.require_ctrl);

        let f8 = parse_ptt_hotkey("F8").expect("F8");
        assert_eq!(f8.trigger_vk, 0x77);

        let combo = parse_ptt_hotkey("Ctrl+Space").expect("Ctrl+Space");
        assert!(combo.require_ctrl);
        assert_eq!(combo.trigger_vk, 0x20);

        let alt_v = parse_ptt_hotkey("Alt+V").expect("Alt+V");
        assert!(alt_v.require_alt);
        assert_eq!(alt_v.trigger_vk, b'V' as u32);
    }
}
