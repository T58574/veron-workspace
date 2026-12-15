//! Platform-specific OS integration (Windows Win32 APIs and Unix equivalents).
//!
//! Keeps all `unsafe` Win32/COM interop behind small, safe seams:
//! - AppUserModelID for proper Windows Task Manager / Taskbar grouping
//! - Owner-only filesystem ACLs (NTFS DACL on Windows, chmod 0700/0600 on Unix)
//! - Windows DPAPI (`CryptProtectData` / `CryptUnprotectData`) for wrapping the local vault key
//! - WebView2 `ProcessFailed` auto-recovery hook
//! - Process exit waiter for portable self-update

use std::path::Path;

/// Sets the Windows Application User Model ID so Task Manager, Taskbar, and
/// child WebView2 processes group cleanly under "Veron".
pub fn set_app_user_model_id(app_id: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
        let wide: Vec<u16> = std::ffi::OsStr::new(app_id)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let _ = SetCurrentProcessExplicitAppUserModelID(wide.as_ptr());
        }
    }
    #[cfg(not(windows))]
    {
        let _ = app_id;
    }
}

/// Restricts a file or directory to the current OS user only.
///
/// - On Unix: sets mode `0o700` for directories and `0o600` for files.
/// - On Windows: replaces the NTFS DACL with a protected owner-only ACL granting
///   Full Control exclusively to the current user's SID (and SYSTEM so Windows
///   security/backup services don't fail on locked profiles).
pub fn restrict_path_to_current_user(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if path.is_dir() { 0o700 } else { 0o600 };
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
            .map_err(|e| format!("chmod {:o} failed for {}: {}", mode, path.display(), e))
    }

    #[cfg(windows)]
    {
        windows_impl::restrict_ntfs_acl(path)
    }
}

/// Protects secret key material using the OS user credential store.
///
/// On Windows this uses DPAPI (`CryptProtectData` with `CRYPTPROTECT_UI_FORBIDDEN`),
/// binding decryption to the current Windows user account without prompting.
#[cfg(windows)]
pub fn dpapi_protect(plaintext: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
    windows_impl::dpapi_protect(plaintext, entropy)
}

/// Unprotects secret key material previously wrapped with [`dpapi_protect`].
#[cfg(windows)]
pub fn dpapi_unprotect(ciphertext: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
    windows_impl::dpapi_unprotect(ciphertext, entropy)
}

/// Waits up to `timeout_ms` for a process with `pid` to exit.
/// Returns `true` if the process has exited (or was not found), `false` on timeout.
pub fn wait_for_pid_exit(pid: u32, timeout_ms: u32) -> bool {
    if pid == 0 {
        return true;
    }

    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
        use windows_sys::Win32::System::Threading::{
            OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
        };
        unsafe {
            let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if handle.is_null() {
                return true;
            }
            let wait = WaitForSingleObject(handle, timeout_ms);
            CloseHandle(handle);
            wait == WAIT_OBJECT_0
        }
    }

    #[cfg(not(windows))]
    {
        let start = std::time::Instant::now();
        let timeout = std::time::Duration::from_millis(timeout_ms as u64);
        while start.elapsed() < timeout {
            let alive = std::process::Command::new("kill")
                .args(["-0", &pid.to_string()])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if !alive {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        false
    }
}

/// Hooks WebView2's `ICoreWebView2::add_ProcessFailed` event on Windows so that
/// killing `msedgewebview2.exe` externally triggers seamless UI recovery instead
/// of leaving Veron stuck on a permanent white screen.
#[cfg(windows)]
pub fn attach_webview_process_failed_handler(
    webview: &wry::WebView,
    proxy: tao::event_loop::EventLoopProxy<crate::browser::BrowserEvent>,
    is_child: bool,
) {
    windows_impl::attach_process_failed(webview, proxy, is_child);
}

#[cfg(not(windows))]
pub fn attach_webview_process_failed_handler(
    _webview: &wry::WebView,
    _proxy: tao::event_loop::EventLoopProxy<crate::browser::BrowserEvent>,
    _is_child: bool,
) {
}

#[cfg(windows)]
mod windows_impl {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, ERROR_SUCCESS, HLOCAL};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        SetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    use windows_sys::Win32::Security::{
        GetSecurityDescriptorDacl, GetTokenInformation, TokenUser, ACL, DACL_SECURITY_INFORMATION,
        PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, TOKEN_QUERY, TOKEN_USER,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    fn to_wide_null(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    fn current_user_sid_string() -> Result<String, String> {
        unsafe {
            let mut token = null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return Err("OpenProcessToken failed".to_string());
            }

            let mut needed = 0u32;
            let _ = GetTokenInformation(token, TokenUser, null_mut(), 0, &mut needed);
            if needed == 0 {
                CloseHandle(token);
                return Err("GetTokenInformation returned 0 bytes".to_string());
            }

            let mut buf = vec![0u8; needed as usize];
            let ok = GetTokenInformation(
                token,
                TokenUser,
                buf.as_mut_ptr() as *mut _,
                needed,
                &mut needed,
            );
            CloseHandle(token);
            if ok == 0 {
                return Err("GetTokenInformation(TokenUser) failed".to_string());
            }

            let token_user = &*(buf.as_ptr() as *const TOKEN_USER);
            let mut sid_ptr: *mut u16 = null_mut();
            if ConvertSidToStringSidW(token_user.User.Sid, &mut sid_ptr) == 0 || sid_ptr.is_null() {
                return Err("ConvertSidToStringSidW failed".to_string());
            }

            let mut len = 0usize;
            while *sid_ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(sid_ptr, len);
            let sid_str = String::from_utf16_lossy(slice);
            LocalFree(sid_ptr as HLOCAL);
            Ok(sid_str)
        }
    }

    pub fn restrict_ntfs_acl(path: &Path) -> Result<(), String> {
        let user_sid = current_user_sid_string()?;
        // Protected DACL: inherit nothing from parent; Full Control only for current user and SYSTEM.
        let sddl = if path.is_dir() {
            format!("D:P(A;OICI;FA;;;{user_sid})(A;OICI;FA;;;SY)")
        } else {
            format!("D:P(A;;FA;;;{user_sid})(A;;FA;;;SY)")
        };

        let sddl_wide = to_wide_null(OsStr::new(&sddl));
        let mut path_wide = to_wide_null(path.as_os_str());

        unsafe {
            let mut sd: PSECURITY_DESCRIPTOR = null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl_wide.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                null_mut(),
            ) == 0
                || sd.is_null()
            {
                return Err(format!(
                    "ConvertStringSecurityDescriptorToSecurityDescriptorW failed for {}",
                    path.display()
                ));
            }

            let mut dacl_present = 0i32;
            let mut dacl_defaulted = 0i32;
            let mut dacl: *mut ACL = null_mut();
            let got_dacl =
                GetSecurityDescriptorDacl(sd, &mut dacl_present, &mut dacl, &mut dacl_defaulted);

            let result = if got_dacl != 0 && dacl_present != 0 {
                let status = SetNamedSecurityInfoW(
                    path_wide.as_mut_ptr(),
                    SE_FILE_OBJECT,
                    DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                    null_mut(),
                    null_mut(),
                    dacl,
                    null_mut(),
                );
                if status == ERROR_SUCCESS {
                    Ok(())
                } else {
                    Err(format!(
                        "SetNamedSecurityInfoW returned error {} for {}",
                        status,
                        path.display()
                    ))
                }
            } else {
                Err(format!(
                    "GetSecurityDescriptorDacl failed for {}",
                    path.display()
                ))
            };

            LocalFree(sd as HLOCAL);
            result
        }
    }

    pub fn dpapi_protect(plaintext: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
        let mut in_buf = plaintext.to_vec();
        let mut ent_buf = entropy.to_vec();
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: in_buf.len() as u32,
            pbData: in_buf.as_mut_ptr(),
        };
        let ent_blob = CRYPT_INTEGER_BLOB {
            cbData: ent_buf.len() as u32,
            pbData: ent_buf.as_mut_ptr(),
        };
        let mut out_blob = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: null_mut(),
        };

        unsafe {
            let ok = CryptProtectData(
                &in_blob,
                null(),
                &ent_blob,
                null_mut(),
                null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            );
            if ok == 0 || out_blob.pbData.is_null() {
                return Err("CryptProtectData failed".to_string());
            }
            let out =
                std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec();
            LocalFree(out_blob.pbData as HLOCAL);
            Ok(out)
        }
    }

    pub fn dpapi_unprotect(ciphertext: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
        let mut in_buf = ciphertext.to_vec();
        let mut ent_buf = entropy.to_vec();
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: in_buf.len() as u32,
            pbData: in_buf.as_mut_ptr(),
        };
        let ent_blob = CRYPT_INTEGER_BLOB {
            cbData: ent_buf.len() as u32,
            pbData: ent_buf.as_mut_ptr(),
        };
        let mut out_blob = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: null_mut(),
        };

        unsafe {
            let ok = CryptUnprotectData(
                &in_blob,
                null_mut(),
                &ent_blob,
                null_mut(),
                null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            );
            if ok == 0 || out_blob.pbData.is_null() {
                return Err("CryptUnprotectData failed".to_string());
            }
            let out =
                std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec();
            LocalFree(out_blob.pbData as HLOCAL);
            Ok(out)
        }
    }

    pub fn attach_process_failed(
        webview: &wry::WebView,
        proxy: tao::event_loop::EventLoopProxy<crate::browser::BrowserEvent>,
        is_child: bool,
    ) {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_PROCESS_FAILED_KIND,
            COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
            COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
            COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE,
        };
        use webview2_com::ProcessFailedEventHandler;
        use wry::WebViewExtWindows;

        let controller = webview.controller();
        let core = match unsafe { controller.CoreWebView2() } {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("Could not obtain ICoreWebView2 for crash recovery: {:?}", e);
                return;
            }
        };

        let handler = ProcessFailedEventHandler::create(Box::new(move |_sender, args| {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND(0);
            if let Some(args) = args {
                let _ = unsafe { args.ProcessFailedKind(&mut kind) };
            }

            let is_browser_exit = kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED;
            let is_render_crash = kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE;

            if is_browser_exit || is_render_crash {
                tracing::warn!(
                    is_child,
                    kind = kind.0,
                    is_browser_exit,
                    "WebView2 ProcessFailed detected; scheduling automatic recovery"
                );
                let _ = proxy.send_event(crate::browser::BrowserEvent::WebViewProcessFailed {
                    is_child,
                    needs_recreate: is_browser_exit,
                });
            }
            Ok(())
        }));

        let mut token = 0i64;
        if let Err(e) = unsafe { core.add_ProcessFailed(&handler, &mut token) } {
            tracing::warn!("Failed to register WebView2 ProcessFailed handler: {:?}", e);
        }
    }
}
