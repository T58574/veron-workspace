//! Real-time streaming diff text injection via Win32 `SendInput`.
//! Works seamlessly in Veron terminals and any background Windows application.

pub const VERON_VOICE_EXTRA_INFO: usize = 0x564E_5643; // "VNVC"

/// Computes minimal `(backspace_count, text_to_append)` to transform `prev` into `next`
/// using the longest common Unicode character prefix.
pub fn compute_streaming_diff(prev: &str, next: &str) -> (usize, String) {
    if prev == next {
        return (0, String::new());
    }
    let prev_chars: Vec<char> = prev.chars().collect();
    let next_chars: Vec<char> = next.chars().collect();
    let max_lcp = prev_chars.len().min(next_chars.len());
    let mut lcp = 0usize;
    while lcp < max_lcp && prev_chars[lcp] == next_chars[lcp] {
        lcp += 1;
    }
    let backspaces = prev_chars.len() - lcp;
    let append: String = next_chars[lcp..].iter().collect();
    (backspaces, append)
}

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

/// Releases logical modifier keys before streaming text injection so combo
/// push-to-talk hotkeys (e.g. `Ctrl+Space`, `Alt+V`) never turn injected
/// `VK_BACK` or Unicode events into `Ctrl+Backspace` / shortcuts.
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

#[cfg(windows)]
pub fn inject_diff(backspaces: usize, append: &str) -> Result<(), String> {
    use std::mem::size_of;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        KEYEVENTF_SCANCODE, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, VK_BACK, VK_RETURN,
    };

    if backspaces == 0 && append.is_empty() {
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

    let mut inputs = Vec::with_capacity((backspaces + append.len()) * 2);
    for _ in 0..backspaces {
        inputs.push(make_scan(VK_BACK, false));
        inputs.push(make_scan(VK_BACK, true));
    }

    for ch in append.chars() {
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

    for batch in inputs.chunks(64) {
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
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn inject_diff(_backspaces: usize, _append: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streaming_diff_handles_append_revision_and_cyrillic() {
        assert_eq!(compute_streaming_diff("привет", "привет"), (0, "".into()));
        assert_eq!(
            compute_streaming_diff("привет", "привет мир"),
            (0, " мир".into())
        );
        assert_eq!(
            compute_streaming_diff("привет мир", "привет всем"),
            (3, "всем".into())
        );
        assert_eq!(compute_streaming_diff("abc", "xyz"), (3, "xyz".into()));
    }
}
