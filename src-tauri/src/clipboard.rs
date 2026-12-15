#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
const MAX_CLIPBOARD_IMAGE_BYTES: usize = 50 * 1024 * 1024;

/// Wraps a raw Win32 `CF_DIB` payload with a 14-byte `BITMAPFILEHEADER` so
/// standard image decoders (browsers, canvas, `createImageBitmap`) can read it
/// directly as `image/bmp`.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn dib_to_bmp(dib: &[u8]) -> Option<Vec<u8>> {
    if dib.len() < 40 || dib.len() > MAX_CLIPBOARD_IMAGE_BYTES {
        return None;
    }

    let bi_size = u32::from_le_bytes(dib[0..4].try_into().ok()?);
    if bi_size < 40 || (bi_size as usize) > dib.len() {
        return None;
    }

    let bi_bit_count = u16::from_le_bytes(dib[14..16].try_into().ok()?);
    let bi_compression = u32::from_le_bytes(dib[16..20].try_into().ok()?);
    let bi_clr_used = u32::from_le_bytes(dib[32..36].try_into().ok()?);

    const BI_BITFIELDS: u32 = 3;
    let color_table_bytes: u32 = if bi_clr_used > 0 {
        bi_clr_used.checked_mul(4)?
    } else if bi_bit_count > 0 && bi_bit_count <= 8 {
        1u32.checked_shl(bi_bit_count as u32)?.checked_mul(4)?
    } else if bi_size == 40 && bi_compression == BI_BITFIELDS {
        // BITMAPINFOHEADER + BI_BITFIELDS stores 3 DWORD color masks after the 40-byte header.
        // BITMAPV4HEADER (108) and BITMAPV5HEADER (124) include the masks inside biSize.
        12
    } else {
        0
    };

    let pixel_offset = 14u32.checked_add(bi_size)?.checked_add(color_table_bytes)?;
    let dib_len_u32 = u32::try_from(dib.len()).ok()?;
    let file_size = 14u32.checked_add(dib_len_u32)?;
    if pixel_offset > file_size {
        return None;
    }

    let mut bmp = Vec::with_capacity(file_size as usize);
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&file_size.to_le_bytes());
    bmp.extend_from_slice(&[0u8; 4]);
    bmp.extend_from_slice(&pixel_offset.to_le_bytes());
    bmp.extend_from_slice(dib);
    Some(bmp)
}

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

#[cfg(windows)]
pub fn get_clipboard_image() -> Result<Option<(Vec<u8>, &'static str)>, String> {
    extern "system" {
        fn OpenClipboard(hWndNewOwner: *mut std::ffi::c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn GetClipboardData(uFormat: u32) -> *mut std::ffi::c_void;
        fn GlobalLock(hMem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
        fn GlobalUnlock(hMem: *mut std::ffi::c_void) -> i32;
        fn GlobalSize(hMem: *mut std::ffi::c_void) -> usize;
        fn IsClipboardFormatAvailable(format: u32) -> i32;
        fn RegisterClipboardFormatW(lpszFormat: *const u16) -> u32;
    }

    const CF_DIB: u32 = 8;
    const PNG_NAME: [u16; 4] = [b'P' as u16, b'N' as u16, b'G' as u16, 0];

    unsafe fn read_format_bytes(format: u32) -> Option<Vec<u8>> {
        let h_mem = GetClipboardData(format);
        if h_mem.is_null() {
            return None;
        }
        let size = GlobalSize(h_mem);
        if size == 0 || size > MAX_CLIPBOARD_IMAGE_BYTES {
            return None;
        }
        let p_lock = GlobalLock(h_mem) as *const u8;
        if p_lock.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(p_lock, size).to_vec();
        GlobalUnlock(h_mem);
        Some(bytes)
    }

    unsafe {
        let png_format = RegisterClipboardFormatW(PNG_NAME.as_ptr());
        let has_png = png_format != 0 && IsClipboardFormatAvailable(png_format) != 0;
        let has_dib = IsClipboardFormatAvailable(CF_DIB) != 0;
        if !has_png && !has_dib {
            return Ok(None);
        }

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

        let result = if has_png {
            if let Some(png_bytes) = read_format_bytes(png_format) {
                Some((png_bytes, "image/png"))
            } else if has_dib {
                read_format_bytes(CF_DIB)
                    .and_then(|dib| dib_to_bmp(&dib))
                    .map(|bmp| (bmp, "image/bmp"))
            } else {
                None
            }
        } else if has_dib {
            read_format_bytes(CF_DIB)
                .and_then(|dib| dib_to_bmp(&dib))
                .map(|bmp| (bmp, "image/bmp"))
        } else {
            None
        };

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

#[cfg(target_os = "linux")]
pub fn get_clipboard_image() -> Result<Option<(Vec<u8>, &'static str)>, String> {
    use std::process::Command;

    const IMAGE_MIMES: &[&str] = &["image/png", "image/webp", "image/jpeg", "image/bmp"];

    if which::which("wl-paste").is_ok() {
        if let Ok(types_out) = Command::new("wl-paste").arg("--list-types").output() {
            if types_out.status.success() {
                let types_str = String::from_utf8_lossy(&types_out.stdout);
                for &mime in IMAGE_MIMES {
                    if types_str.lines().any(|line| line.trim() == mime) {
                        if let Ok(img_out) = Command::new("wl-paste")
                            .args(["--no-newline", "--type", mime])
                            .output()
                        {
                            if img_out.status.success()
                                && !img_out.stdout.is_empty()
                                && img_out.stdout.len() <= MAX_CLIPBOARD_IMAGE_BYTES
                            {
                                return Ok(Some((img_out.stdout, mime)));
                            }
                        }
                    }
                }
            }
        }
        return Ok(None);
    }

    if which::which("xclip").is_ok() {
        if let Ok(targets_out) = Command::new("xclip")
            .args(["-selection", "clipboard", "-t", "TARGETS", "-o"])
            .output()
        {
            if targets_out.status.success() {
                let targets_str = String::from_utf8_lossy(&targets_out.stdout);
                for &mime in IMAGE_MIMES {
                    if targets_str.lines().any(|line| line.trim() == mime) {
                        if let Ok(img_out) = Command::new("xclip")
                            .args(["-selection", "clipboard", "-t", mime, "-o"])
                            .output()
                        {
                            if img_out.status.success()
                                && !img_out.stdout.is_empty()
                                && img_out.stdout.len() <= MAX_CLIPBOARD_IMAGE_BYTES
                            {
                                return Ok(Some((img_out.stdout, mime)));
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(None)
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn get_clipboard_image() -> Result<Option<(Vec<u8>, &'static str)>, String> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::dib_to_bmp;

    #[cfg(windows)]
    use super::*;

    #[cfg(not(windows))]
    use super::{available_helper, get_clipboard, run_helper, set_clipboard};

    #[test]
    fn test_dib_to_bmp_24bit_rgb() {
        let mut dib = vec![0u8; 40 + 4];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes()); // biSize
        dib[4..8].copy_from_slice(&1i32.to_le_bytes()); // width = 1
        dib[8..12].copy_from_slice(&1i32.to_le_bytes()); // height = 1
        dib[12..14].copy_from_slice(&1u16.to_le_bytes()); // planes = 1
        dib[14..16].copy_from_slice(&24u16.to_le_bytes()); // 24 bpp
        dib[16..20].copy_from_slice(&0u32.to_le_bytes()); // BI_RGB

        let bmp = dib_to_bmp(&dib).expect("valid 24-bit DIB should convert");
        assert_eq!(&bmp[0..2], b"BM");
        assert_eq!(u32::from_le_bytes(bmp[2..6].try_into().unwrap()), 14 + 44);
        assert_eq!(u32::from_le_bytes(bmp[10..14].try_into().unwrap()), 14 + 40);
        assert_eq!(&bmp[14..], dib.as_slice());
    }

    #[test]
    fn test_dib_to_bmp_32bit_bitfields_adds_mask_offset() {
        let mut dib = vec![0u8; 40 + 12 + 4];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes());
        dib[14..16].copy_from_slice(&32u16.to_le_bytes());
        dib[16..20].copy_from_slice(&3u32.to_le_bytes()); // BI_BITFIELDS

        let bmp = dib_to_bmp(&dib).expect("valid 32-bit BI_BITFIELDS DIB should convert");
        assert_eq!(
            u32::from_le_bytes(bmp[10..14].try_into().unwrap()),
            14 + 40 + 12
        );
    }

    #[test]
    fn test_dib_to_bmp_8bit_palette() {
        let mut dib = vec![0u8; 40 + 256 * 4 + 4];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes());
        dib[14..16].copy_from_slice(&8u16.to_le_bytes());

        let bmp = dib_to_bmp(&dib).expect("valid 8-bit DIB should convert");
        assert_eq!(
            u32::from_le_bytes(bmp[10..14].try_into().unwrap()),
            14 + 40 + 256 * 4
        );
    }

    #[test]
    fn test_dib_to_bmp_rejects_truncated_or_invalid_header() {
        assert!(dib_to_bmp(&[0u8; 10]).is_none());

        let mut bad_size = vec![0u8; 44];
        bad_size[0..4].copy_from_slice(&12u32.to_le_bytes()); // < 40
        assert!(dib_to_bmp(&bad_size).is_none());

        let mut huge_size = vec![0u8; 44];
        huge_size[0..4].copy_from_slice(&1000u32.to_le_bytes()); // > len
        assert!(dib_to_bmp(&huge_size).is_none());
    }

    #[test]
    #[cfg(windows)]
    fn test_clipboard_roundtrip() {
        let previous = get_clipboard().ok();
        let test_str = "veron-test-clipboard-roundtrip-9876";
        let res = set_clipboard(test_str);
        assert!(res.is_ok(), "set_clipboard should succeed: {:?}", res);
        let read = get_clipboard();
        if let Some(prev) = previous {
            let _ = set_clipboard(&prev);
        }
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
