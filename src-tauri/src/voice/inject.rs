//! Finalized transcript text injection via Win32 `SendInput`.
//! Works seamlessly in Veron terminals and any background Windows application.

pub const VERON_VOICE_EXTRA_INFO: usize = 0x564E_5643; // "VNVC"

/// Joins TinyASR words into printable text respecting each word's `join` flag.
pub fn format_tinyasr_words(words: &[tinyasr::Word], need_leading_space: bool) -> String {
    let mut out = String::new();
    let mut emitted_any = false;
    for w in words {
        let t = w.text.trim();
        if t.is_empty() {
            continue;
        }
        let add_space = if !emitted_any {
            need_leading_space && !w.join
        } else {
            !w.join
        };
        if add_space {
            out.push(' ');
        }
        out.push_str(t);
        emitted_any = true;
    }
    out
}

/// Releases logical modifier keys before text injection so combo push-to-talk
/// hotkeys (e.g. `Ctrl+Space`, `Alt+V`) never turn injected Unicode events into
/// unintended shortcuts.
#[cfg(windows)]
pub fn release_combo_modifiers(ctrl: bool, alt: bool, shift: bool, win: bool) {
    use std::mem::size_of;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
        KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC, VK_LCONTROL,
        VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN,
    };

    let make_up = |vk: u16, ext: bool| -> INPUT {
        let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
        let mut flags = KEYEVENTF_KEYUP;
        if scan != 0 {
            flags |= KEYEVENTF_SCANCODE;
        }
        if ext {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: if scan == 0 { vk } else { 0 },
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: VERON_VOICE_EXTRA_INFO,
                },
            },
        }
    };

    let mut inputs = Vec::with_capacity(8);
    if ctrl {
        inputs.push(make_up(VK_LCONTROL, false));
        inputs.push(make_up(VK_RCONTROL, true));
    }
    if alt {
        inputs.push(make_up(VK_LMENU, false));
        inputs.push(make_up(VK_RMENU, true));
    }
    if shift {
        inputs.push(make_up(VK_LSHIFT, false));
        inputs.push(make_up(VK_RSHIFT, false));
    }
    if win {
        inputs.push(make_up(VK_LWIN, true));
        inputs.push(make_up(VK_RWIN, true));
    }
    if !inputs.is_empty() {
        unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<INPUT>() as i32,
            );
        }
    }
}

#[cfg(not(windows))]
pub fn release_combo_modifiers(_ctrl: bool, _alt: bool, _shift: bool, _win: bool) {}

/// Replays a clean tap (key-down + key-up) for a quick press on a non-modifier
/// push-to-talk key (such as `Backquote` or `CapsLock`) so normal typing and
/// toggles keep working.
#[cfg(windows)]
pub fn replay_key_tap(vk: u16) {
    use std::mem::size_of;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
        KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC,
    };

    let is_extended = matches!(
        vk,
        0x21..=0x28 | 0x2C..=0x2E | 0x5B | 0x5C | 0x6F | 0x90 | 0xA3 | 0xA5
    );
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
    let make = |up: bool| -> INPUT {
        let mut flags = 0u32;
        if scan != 0 {
            flags |= KEYEVENTF_SCANCODE;
        }
        if is_extended {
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
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: VERON_VOICE_EXTRA_INFO,
                },
            },
        }
    };

    let inputs = [make(false), make(true)];
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        );
    }
}

#[cfg(not(windows))]
pub fn replay_key_tap(_vk: u16) {}

/// Sends a harmless unassigned virtual-key tap (`VK_NONAME`) so releasing a
/// standalone Alt push-to-talk key does not focus the active window's menu bar.
#[cfg(windows)]
pub fn send_menu_mask_key() {
    use std::mem::size_of;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    };

    const VK_NONAME: u16 = 0xFC;
    let make = |up: bool| -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_NONAME,
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: VERON_VOICE_EXTRA_INFO,
                },
            },
        }
    };

    let inputs = [make(false), make(true)];
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        );
    }
}

#[cfg(not(windows))]
pub fn send_menu_mask_key() {}

/// Injects finalized UTF-16 text into the focused control via Win32 `SendInput`
/// in small paced chunks so terminals (WebView2 / xterm.js / ConPTY) never drop
/// characters on long transcripts.
#[cfg(windows)]
pub fn inject_text(text: &str) -> Result<(), String> {
    use std::mem::size_of;
    use std::time::Duration;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        KEYEVENTF_SCANCODE, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, VK_RETURN,
    };

    if text.is_empty() {
        return Ok(());
    }

    let make_scan = |vk: u16, up: bool| -> INPUT {
        let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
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
                        KEYEVENTF_SCANCODE | if up { KEYEVENTF_KEYUP } else { 0 }
                    },
                    time: 0,
                    dwExtraInfo: VERON_VOICE_EXTRA_INFO,
                },
            },
        }
    };

    let make_unicode = |unit: u16, up: bool| -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: unit,
                    dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: VERON_VOICE_EXTRA_INFO,
                },
            },
        }
    };

    let mut inputs = Vec::with_capacity(text.len() * 2);
    for ch in text.chars() {
        if ch == '\n' {
            inputs.push(make_scan(VK_RETURN, false));
            inputs.push(make_scan(VK_RETURN, true));
        } else if ch == '\r' {
            continue;
        } else {
            let mut buf = [0u16; 2];
            for unit in ch.encode_utf16(&mut buf) {
                inputs.push(make_unicode(*unit, false));
                inputs.push(make_unicode(*unit, true));
            }
        }
    }

    let chunks: Vec<&[INPUT]> = inputs.chunks(64).collect();
    let total_chunks = chunks.len();
    for (idx, batch) in chunks.into_iter().enumerate() {
        let sent = unsafe {
            SendInput(
                batch.len() as u32,
                batch.as_ptr(),
                size_of::<INPUT>() as i32,
            )
        };
        if sent as usize != batch.len() {
            return Err(format!(
                "SendInput delivered {}/{} voice input events",
                sent,
                batch.len()
            ));
        }
        if idx + 1 < total_chunks {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn inject_text(_text: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, join: bool) -> tinyasr::Word {
        tinyasr::Word {
            text: text.to_string(),
            start: 0.0,
            end: 0.0,
            join,
        }
    }

    #[test]
    fn formats_tinyasr_words_with_spacing_join_and_cyrillic() {
        let words = [word("Привет,", false), word("мир", false), word("!", true)];
        assert_eq!(format_tinyasr_words(&words, false), "Привет, мир!");
        assert_eq!(format_tinyasr_words(&words, true), " Привет, мир!");

        let joined = [word("те", false), word("ст", true)];
        assert_eq!(format_tinyasr_words(&joined, false), "тест");

        let empty = [word("  ", false), word("ok", false)];
        assert_eq!(format_tinyasr_words(&empty, false), "ok");
    }
}
