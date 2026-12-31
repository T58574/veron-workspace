//! Configurable global Push-to-Talk hotkey listener using Win32 `WH_KEYBOARD_LL`.
//!
//! Supports both standalone modifier keys (`RightCtrl`, `RightAlt`, etc.) and
//! single-key or modifier combos (`F8`, `Backquote`, `Ctrl+Space`, `Alt+V`).
//! Always ignores injected events (`LLKHF_INJECTED`) so Veron's own `SendInput`
//! never loops.

use parking_lot::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PttEvent {
    Pressed,
    Released { menu_mask_alt: bool },
    Cancelled,
    CancelledAndReplayTap(u16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedPttHotkey {
    pub require_ctrl: bool,
    pub require_alt: bool,
    pub require_shift: bool,
    pub require_win: bool,
    pub is_standalone_mod: bool,
    pub trigger_vk: u32,
}

impl ParsedPttHotkey {
    pub fn has_modifiers(&self) -> bool {
        self.require_ctrl || self.require_alt || self.require_shift || self.require_win
    }
}

/// Packs `Option<ParsedPttHotkey>` into a `u64` for lock-free access inside the
/// Win32 low-level keyboard hook callback.
///
/// Layout:
/// - bit 0: enabled (1 = Some, 0 = None)
/// - bit 1: require_ctrl
/// - bit 2: require_alt
/// - bit 3: require_shift
/// - bit 4: require_win
/// - bit 5: is_standalone_mod
/// - bits 16..48: trigger_vk (`u32`)
pub fn pack_hotkey(hk: Option<ParsedPttHotkey>) -> u64 {
    let Some(hk) = hk else {
        return 0;
    };
    let mut bits = 1u64;
    if hk.require_ctrl {
        bits |= 1 << 1;
    }
    if hk.require_alt {
        bits |= 1 << 2;
    }
    if hk.require_shift {
        bits |= 1 << 3;
    }
    if hk.require_win {
        bits |= 1 << 4;
    }
    if hk.is_standalone_mod {
        bits |= 1 << 5;
    }
    bits | ((hk.trigger_vk as u64) << 16)
}

pub fn unpack_hotkey(bits: u64) -> Option<ParsedPttHotkey> {
    if (bits & 1) == 0 {
        return None;
    }
    Some(ParsedPttHotkey {
        require_ctrl: (bits & (1 << 1)) != 0,
        require_alt: (bits & (1 << 2)) != 0,
        require_shift: (bits & (1 << 3)) != 0,
        require_win: (bits & (1 << 4)) != 0,
        is_standalone_mod: (bits & (1 << 5)) != 0,
        trigger_vk: (bits >> 16) as u32,
    })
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
                is_standalone_mod: true,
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
        is_standalone_mod: false,
        trigger_vk: vk,
    })
}

#[derive(Default)]
pub struct HotkeyStatus {
    pub registered: bool,
    pub error: Option<String>,
}

pub struct PttHotkeyHandle {
    desired_bits: Arc<AtomicU64>,
    status: Arc<Mutex<HotkeyStatus>>,
}

impl PttHotkeyHandle {
    pub fn update_spec(&self, spec: Option<&str>) {
        match spec.map(str::trim).filter(|s| !s.is_empty()) {
            None => {
                self.desired_bits.store(0, Ordering::Release);
                *self.status.lock() = HotkeyStatus {
                    registered: false,
                    error: None,
                };
            }
            Some(raw) => match parse_ptt_hotkey(raw) {
                Ok(parsed) => {
                    self.desired_bits
                        .store(pack_hotkey(Some(parsed)), Ordering::Release);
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
                    self.desired_bits.store(0, Ordering::Release);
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
        if let Some(hk) = unpack_hotkey(self.desired_bits.load(Ordering::Acquire)) {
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
    let desired_bits = Arc::new(AtomicU64::new(0));
    let status = Arc::new(Mutex::new(HotkeyStatus::default()));
    let handle = Arc::new(PttHotkeyHandle {
        desired_bits: desired_bits.clone(),
        status: status.clone(),
    });
    handle.update_spec(initial_spec);

    #[cfg(windows)]
    win::spawn_hook_thread(desired_bits, status, tx);

    #[cfg(not(windows))]
    let _ = tx;

    handle
}

#[cfg(windows)]
mod win {
    use super::{unpack_hotkey, HotkeyStatus, PttEvent};
    use parking_lot::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::mpsc::SyncSender;
    use std::sync::{Arc, OnceLock};
    use std::time::Instant;
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
        UnhookWindowsHookEx, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL, WM_KEYDOWN,
        WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    const TAP_THRESHOLD_MS: u64 = 180;

    struct HookCtx {
        desired_bits: Arc<AtomicU64>,
        tx: SyncSender<PttEvent>,
        active: AtomicBool,
        swallow_next_trigger_up: AtomicBool,
        press_ts_ms: AtomicU64,
        clock: Instant,
    }

    static HOOK_CTX: OnceLock<HookCtx> = OnceLock::new();

    #[inline]
    fn key_down_async(vk: u32) -> bool {
        unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
    }

    #[inline]
    fn is_alt_vk(vk: u32) -> bool {
        matches!(vk, 0x12 | 0xA4 | 0xA5)
    }

    /// Reads live OS modifier state excluding `exclude_vk` itself so standalone
    /// modifier triggers and exact combo checks never suffer from stale state.
    fn other_modifiers_down(exclude_vk: u32) -> (bool, bool, bool, bool) {
        let ctrl = (exclude_vk != 0xA2 && key_down_async(0xA2))
            || (exclude_vk != 0xA3 && key_down_async(0xA3));
        let alt = (exclude_vk != 0xA4 && key_down_async(0xA4))
            || (exclude_vk != 0xA5 && key_down_async(0xA5));
        let shift = (exclude_vk != 0xA0 && key_down_async(0xA0))
            || (exclude_vk != 0xA1 && key_down_async(0xA1));
        let win = (exclude_vk != 0x5B && key_down_async(0x5B))
            || (exclude_vk != 0x5C && key_down_async(0x5C));
        (ctrl, alt, shift, win)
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

                let Some(hk) = unpack_hotkey(ctx.desired_bits.load(Ordering::Acquire)) else {
                    return CallNextHookEx(std::ptr::null_mut(), n_code, w_param, l_param);
                };

                let vk = kb.vkCode;
                let msg = w_param as u32;
                let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
                let now_ms = ctx.clock.elapsed().as_millis() as u64;
                let is_active = ctx.active.load(Ordering::Relaxed);

                if hk.is_standalone_mod {
                    // Never swallow standalone modifiers: layout switching and OS chords keep working.
                    if vk == hk.trigger_vk {
                        if is_down && !is_active {
                            let (c, a, s, w) = other_modifiers_down(vk);
                            if !c && !a && !s && !w {
                                ctx.active.store(true, Ordering::Relaxed);
                                ctx.press_ts_ms.store(now_ms, Ordering::Relaxed);
                                let _ = ctx.tx.try_send(PttEvent::Pressed);
                            }
                        } else if is_up && is_active {
                            ctx.active.store(false, Ordering::Relaxed);
                            let held_ms =
                                now_ms.saturating_sub(ctx.press_ts_ms.load(Ordering::Relaxed));
                            if held_ms < TAP_THRESHOLD_MS {
                                let _ = ctx.tx.try_send(PttEvent::Cancelled);
                            } else {
                                let _ = ctx.tx.try_send(PttEvent::Released {
                                    menu_mask_alt: is_alt_vk(vk),
                                });
                            }
                        }
                    } else if is_active && is_down {
                        // Any other key pressed while holding the standalone modifier turns it into a chord.
                        ctx.active.store(false, Ordering::Relaxed);
                        let _ = ctx.tx.try_send(PttEvent::Cancelled);
                    }
                    return CallNextHookEx(std::ptr::null_mut(), n_code, w_param, l_param);
                }

                // Non-modifier single key or modifier combo trigger.
                if vk == hk.trigger_vk {
                    if is_down {
                        if is_active {
                            return 1; // Swallow key repeat while dictating
                        }
                        let (c, a, s, w) = other_modifiers_down(vk);
                        let exact_mods = (c == hk.require_ctrl)
                            && (a == hk.require_alt)
                            && (s == hk.require_shift)
                            && (w == hk.require_win);
                        if exact_mods {
                            ctx.active.store(true, Ordering::Relaxed);
                            ctx.swallow_next_trigger_up.store(false, Ordering::Relaxed);
                            ctx.press_ts_ms.store(now_ms, Ordering::Relaxed);
                            let _ = ctx.tx.try_send(PttEvent::Pressed);
                            return 1;
                        }
                    } else if is_up {
                        if is_active {
                            ctx.active.store(false, Ordering::Relaxed);
                            let held_ms =
                                now_ms.saturating_sub(ctx.press_ts_ms.load(Ordering::Relaxed));
                            if !hk.has_modifiers() && held_ms < TAP_THRESHOLD_MS {
                                let _ = ctx.tx.try_send(PttEvent::CancelledAndReplayTap(vk as u16));
                            } else {
                                let _ = ctx.tx.try_send(PttEvent::Released {
                                    menu_mask_alt: false,
                                });
                            }
                            return 1;
                        }
                        if ctx.swallow_next_trigger_up.swap(false, Ordering::Relaxed) {
                            return 1;
                        }
                    }
                } else if is_active && is_up && hk.has_modifiers() {
                    let released_required = (hk.require_ctrl && matches!(vk, 0x11 | 0xA2 | 0xA3))
                        || (hk.require_alt && matches!(vk, 0x12 | 0xA4 | 0xA5))
                        || (hk.require_shift && matches!(vk, 0x10 | 0xA0 | 0xA1))
                        || (hk.require_win && matches!(vk, 0x5B | 0x5C));
                    if released_required {
                        ctx.active.store(false, Ordering::Relaxed);
                        ctx.swallow_next_trigger_up.store(true, Ordering::Relaxed);
                        let _ = ctx.tx.try_send(PttEvent::Released {
                            menu_mask_alt: false,
                        });
                        // Never swallow modifier key-up so OS modifiers never stick.
                    }
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), n_code, w_param, l_param)
    }

    pub fn spawn_hook_thread(
        desired_bits: Arc<AtomicU64>,
        status: Arc<Mutex<HotkeyStatus>>,
        tx: SyncSender<PttEvent>,
    ) {
        let _ = HOOK_CTX.set(HookCtx {
            desired_bits,
            tx,
            active: AtomicBool::new(false),
            swallow_next_trigger_up: AtomicBool::new(false),
            press_ts_ms: AtomicU64::new(0),
            clock: Instant::now(),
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
        assert!(rctrl.is_standalone_mod);
        assert!(!rctrl.has_modifiers());

        let f8 = parse_ptt_hotkey("F8").expect("F8");
        assert_eq!(f8.trigger_vk, 0x77);
        assert!(!f8.is_standalone_mod);
        assert!(!f8.has_modifiers());

        let combo = parse_ptt_hotkey("Ctrl+Space").expect("Ctrl+Space");
        assert!(combo.require_ctrl);
        assert!(!combo.is_standalone_mod);
        assert!(combo.has_modifiers());
        assert_eq!(combo.trigger_vk, 0x20);

        let alt_v = parse_ptt_hotkey("Alt+V").expect("Alt+V");
        assert!(alt_v.require_alt);
        assert!(!alt_v.is_standalone_mod);
        assert_eq!(alt_v.trigger_vk, b'V' as u32);
    }

    #[test]
    fn packs_and_unpacks_hotkey_losslessly() {
        assert_eq!(unpack_hotkey(pack_hotkey(None)), None);

        let cases = [
            "RightCtrl",
            "LeftAlt",
            "F8",
            "Backquote",
            "Ctrl+Space",
            "Ctrl+Shift+Alt+V",
        ];
        for spec in cases {
            let parsed = parse_ptt_hotkey(spec).expect(spec);
            let packed = pack_hotkey(Some(parsed));
            assert_eq!(unpack_hotkey(packed), Some(parsed), "roundtrip for {spec}");
        }
    }
}
