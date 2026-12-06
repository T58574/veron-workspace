#[cfg(windows)]
pub fn set_clipboard(text: &str) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    extern "system" {
        fn OpenClipboard(hWndNewOwner: *mut std::ffi::c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(uFormat: u32, hMem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
        fn GlobalAlloc(uFlags: u32, dwBytes: usize) -> *mut std::ffi::c_void;
        fn GlobalLock(hMem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
        fn GlobalUnlock(hMem: *mut std::ffi::c_void) -> i32;
        fn GlobalFree(hMem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    }

    const CF_UNICODETEXT: u32 = 13;
    const GMEM_MOVEABLE: u32 = 0x0002;

    let wide: Vec<u16> = OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let size_bytes = wide.len() * std::mem::size_of::<u16>();

    unsafe {
        let mut opened = false;
        for _ in 0..5 {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if !opened {
            return Err("Failed to open clipboard".to_string());
        }

        EmptyClipboard();

        let h_mem = GlobalAlloc(GMEM_MOVEABLE, size_bytes);
        if h_mem.is_null() {
            CloseClipboard();
            return Err("GlobalAlloc failed".to_string());
        }

        let p_lock = GlobalLock(h_mem);
        if p_lock.is_null() {
            GlobalFree(h_mem);
            CloseClipboard();
            return Err("GlobalLock failed".to_string());
        }

        std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, p_lock as *mut u8, size_bytes);
        GlobalUnlock(h_mem);

        if SetClipboardData(CF_UNICODETEXT, h_mem).is_null() {
            GlobalFree(h_mem);
            CloseClipboard();
            return Err("SetClipboardData failed".to_string());
        }

        CloseClipboard();
    }
    Ok(())
}

#[cfg(windows)]
pub fn get_clipboard() -> Result<String, String> {
    extern "system" {
        fn OpenClipboard(hWndNewOwner: *mut std::ffi::c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn GetClipboardData(uFormat: u32) -> *mut std::ffi::c_void;
        fn GlobalLock(hMem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
        fn GlobalUnlock(hMem: *mut std::ffi::c_void) -> i32;
    }

    const CF_UNICODETEXT: u32 = 13;

    unsafe {
        let mut opened = false;
        for _ in 0..5 {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if !opened {
            return Err("Failed to open clipboard".to_string());
        }

        let h_mem = GetClipboardData(CF_UNICODETEXT);
        if h_mem.is_null() {
            CloseClipboard();
            return Ok(String::new());
        }

        let p_lock = GlobalLock(h_mem) as *const u16;
        if p_lock.is_null() {
            CloseClipboard();
            return Ok(String::new());
        }

        let mut len = 0;
        while *p_lock.add(len) != 0 {
            len += 1;
        }

        let slice = std::slice::from_raw_parts(p_lock, len);
        let result = String::from_utf16_lossy(slice);

        GlobalUnlock(h_mem);
        CloseClipboard();
        Ok(result)
    }
}

/// Clipboard helper programs, in order of preference.
///
/// Each entry is (write program, write args, read program, read args).
/// Wayland is tried first, then the two common X11 helpers.
#[cfg(target_os = "linux")]
const CLIPBOARD_HELPERS: &[(&str, &[&str], &str, &[&str])] = &[
    ("wl-copy", &[], "wl-paste", &["--no-newline"]),
    (
        "xclip",
        &["-selection", "clipboard"],
        "xclip",
        &["-selection", "clipboard", "-o"],
    ),
    (
        "xsel",
        &["--clipboard", "--input"],
        "xsel",
        &["--clipboard", "--output"],
    ),
];

#[cfg(target_os = "macos")]
const CLIPBOARD_HELPERS: &[(&str, &[&str], &str, &[&str])] = &[("pbcopy", &[], "pbpaste", &[])];

/// Runs a clipboard helper, optionally feeding `input` to its stdin.
#[cfg(not(windows))]
fn run_helper(program: &str, args: &[&str], input: Option<&str>) -> Result<String, String> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let mut cmd = Command::new(program);
    cmd.args(args);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    if input.is_some() {
        cmd.stdin(Stdio::piped());
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start {}: {}", program, e))?;

    if let Some(text) = input {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
    }

    let output = child
        .wait_with_output()
        .map_err(|e| format!("Failed to run {}: {}", program, e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "{} failed: {}",
            program,
            stderr.trim().chars().take(200).collect::<String>()
        ));
    }

    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// Finds the first clipboard helper that is installed.
#[cfg(not(windows))]
fn available_helper() -> Option<(
    &'static str,
    &'static [&'static str],
    &'static str,
    &'static [&'static str],
)> {
    CLIPBOARD_HELPERS
        .iter()
        .find(|(write_program, _, read_program, _)| {
            which::which(write_program).is_ok() && which::which(read_program).is_ok()
        })
        .copied()
}

#[cfg(target_os = "linux")]
const CLIPBOARD_HINT: &str =
    "No clipboard helper found. Install wl-clipboard, xclip or xsel to use the clipboard.";

#[cfg(target_os = "macos")]
const CLIPBOARD_HINT: &str = "No clipboard helper found. Install pbcopy to use the clipboard.";

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn set_clipboard(text: &str) -> Result<(), String> {
    let Some((program, write_args, _, _)) = available_helper() else {
        return Err(CLIPBOARD_HINT.to_string());
    };
    run_helper(program, write_args, Some(text)).map(|_| ())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn get_clipboard() -> Result<String, String> {
    let Some((_, _, read_program, read_args)) = available_helper() else {
        return Err(CLIPBOARD_HINT.to_string());
    };
    run_helper(read_program, read_args, None)
}

/// Other platforms have no clipboard integration.
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn set_clipboard(_text: &str) -> Result<(), String> {
    Err("Clipboard is not supported on this platform".to_string())
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn get_clipboard() -> Result<String, String> {
    Err("Clipboard is not supported on this platform".to_string())
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    use super::*;

    #[cfg(not(windows))]
    use super::{available_helper, get_clipboard, run_helper, set_clipboard};

    #[test]
    #[cfg(windows)]
    fn test_clipboard_roundtrip() {
        let test_str = "veron-test-clipboard-roundtrip-9876";
        let res = set_clipboard(test_str);
        assert!(res.is_ok(), "set_clipboard should succeed: {:?}", res);
        let read = get_clipboard();
        assert!(read.is_ok(), "get_clipboard should succeed: {:?}", read);
        assert_eq!(read.unwrap(), test_str);
    }

    /// The helper plumbing has to feed stdin and read stdout back.
    #[test]
    #[cfg(not(windows))]
    fn test_run_helper_roundtrip() {
        let echoed = run_helper("cat", &[], Some("veron-helper-test")).expect("cat failed");
        assert_eq!(echoed, "veron-helper-test");

        let printed = run_helper("echo", &["hello"], None).expect("echo failed");
        assert_eq!(printed.trim(), "hello");
    }

    /// Without a clipboard helper the API must report the problem instead of
    /// pretending the clipboard is empty.
    #[test]
    #[cfg(not(windows))]
    fn test_clipboard_reports_missing_helper() {
        if available_helper().is_some() {
            // A helper is installed: the roundtrip is covered by the platform
            // specific tests instead.
            return;
        }
        assert!(get_clipboard().is_err());
        assert!(set_clipboard("x").is_err());
    }
}
