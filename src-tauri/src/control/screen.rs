//! Native screen capture with per-thread DPI awareness, downscaling, and JPEG encoding.

use super::{CaptureMeta, MonitorInfo};

/// Computes the target dimensions preserving aspect ratio when wider than `max_width`.
pub fn fit_dimensions(src_w: u32, src_h: u32, max_width: u32) -> (u32, u32) {
    if src_w == 0 || src_h == 0 || max_width == 0 || src_w <= max_width {
        return (src_w, src_h);
    }
    let scale = max_width as f64 / src_w as f64;
    let out_w = max_width.max(1);
    let out_h = ((src_h as f64) * scale).round().max(1.0) as u32;
    (out_w, out_h)
}

#[cfg(windows)]
mod win {
    use super::{fit_dimensions, CaptureMeta, MonitorInfo};
    use chrono::Utc;
    use image::codecs::jpeg::JpegEncoder;
    use image::{imageops::FilterType, RgbImage};
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{LPARAM, RECT};
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
        EnumDisplayMonitors, GetDC, GetDIBits, GetMonitorInfoW, ReleaseDC, SelectObject,
        BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HDC, HMONITOR,
        MONITORINFOEXW, SRCCOPY,
    };
    use windows_sys::Win32::UI::HiDpi::{
        GetDpiForMonitor, SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT,
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetSystemMetrics, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
        SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    };

    const MONITORINFOF_PRIMARY: u32 = 1;

    /// Restores the caller thread's DPI awareness context when dropped so we never
    /// interfere with WebView2 / `tao` window scaling.
    pub struct ThreadDpiGuard(DPI_AWARENESS_CONTEXT);

    impl ThreadDpiGuard {
        pub fn enter() -> Self {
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

    struct EnumState {
        monitors: Vec<MonitorInfo>,
    }

    unsafe extern "system" fn enum_monitor_cb(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let state = &mut *(data as *mut EnumState);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut info.monitorInfo) != 0 {
            let r = info.monitorInfo.rcMonitor;
            let len = info
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.szDevice.len());
            let name = String::from_utf16_lossy(&info.szDevice[..len]);
            let mut dpi_x = 96u32;
            let mut dpi_y = 96u32;
            let scale_factor = if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y)
                == 0
                && dpi_x > 0
            {
                (dpi_x as f64 / 96.0 * 100.0).round() / 100.0
            } else {
                1.0
            };
            let idx = state.monitors.len();
            state.monitors.push(MonitorInfo {
                id: format!("monitor-{}", idx),
                name,
                is_primary: (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0,
                x: r.left,
                y: r.top,
                width: (r.right - r.left).max(0),
                height: (r.bottom - r.top).max(0),
                scale_factor,
            });
        }
        1
    }

    pub fn list_monitors() -> Result<Vec<MonitorInfo>, String> {
        let _dpi = ThreadDpiGuard::enter();
        let mut state = EnumState {
            monitors: Vec::new(),
        };
        unsafe {
            EnumDisplayMonitors(
                ptr::null_mut(),
                ptr::null(),
                Some(enum_monitor_cb),
                &mut state as *mut EnumState as LPARAM,
            );
        }
        Ok(state.monitors)
    }

    fn foreground_window_info() -> (Option<String>, Option<RECT>) {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return (None, None);
            }
            let len = GetWindowTextLengthW(hwnd);
            let title = if len > 0 {
                let mut buf = vec![0u16; (len + 1) as usize];
                let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
                if copied > 0 {
                    Some(String::from_utf16_lossy(&buf[..copied as usize]))
                } else {
                    None
                }
            } else {
                None
            };

            let mut rect = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            let dwm_hr = DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                &mut rect as *mut RECT as *mut c_void,
                size_of::<RECT>() as u32,
            );
            let ok = if dwm_hr == 0 {
                true
            } else {
                GetWindowRect(hwnd, &mut rect) != 0
            };
            (title, if ok { Some(rect) } else { None })
        }
    }

    pub fn capture_screen(
        monitor_id: Option<&str>,
        window_only: bool,
        max_width: u32,
        quality: u8,
    ) -> Result<(Vec<u8>, CaptureMeta), String> {
        let _dpi = ThreadDpiGuard::enter();
        let monitors = list_monitors()?;
        let (fg_title, fg_rect) = foreground_window_info();

        let (origin_x, origin_y, src_w, src_h, chosen_id, scale_factor) = if window_only {
            let rect =
                fg_rect.ok_or_else(|| "No active foreground window to capture".to_string())?;
            let w = (rect.right - rect.left).max(1) as u32;
            let h = (rect.bottom - rect.top).max(1) as u32;
            let scale = monitors
                .iter()
                .find(|m| {
                    rect.left >= m.x
                        && rect.left < m.x + m.width
                        && rect.top >= m.y
                        && rect.top < m.y + m.height
                })
                .map(|m| m.scale_factor)
                .unwrap_or(1.0);
            (
                rect.left,
                rect.top,
                w,
                h,
                "active-window".to_string(),
                scale,
            )
        } else if let Some(req_id) = monitor_id.map(str::trim).filter(|s| !s.is_empty()) {
            if req_id.eq_ignore_ascii_case("all") || req_id.eq_ignore_ascii_case("virtual") {
                let vx = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
                let vy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
                let vw = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) }.max(1) as u32;
                let vh = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) }.max(1) as u32;
                (vx, vy, vw, vh, "virtual".to_string(), 1.0)
            } else {
                let mon = monitors
                    .iter()
                    .find(|m| {
                        m.id.eq_ignore_ascii_case(req_id) || m.name.eq_ignore_ascii_case(req_id)
                    })
                    .ok_or_else(|| format!("Monitor '{}' not found", req_id))?;
                (
                    mon.x,
                    mon.y,
                    mon.width.max(1) as u32,
                    mon.height.max(1) as u32,
                    mon.id.clone(),
                    mon.scale_factor,
                )
            }
        } else if let Some(mon) = monitors
            .iter()
            .find(|m| m.is_primary)
            .or_else(|| monitors.first())
        {
            (
                mon.x,
                mon.y,
                mon.width.max(1) as u32,
                mon.height.max(1) as u32,
                mon.id.clone(),
                mon.scale_factor,
            )
        } else {
            let vx = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
            let vy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
            let vw = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) }.max(1) as u32;
            let vh = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) }.max(1) as u32;
            (vx, vy, vw, vh, "virtual".to_string(), 1.0)
        };

        let bgra = unsafe {
            let screen_dc = GetDC(ptr::null_mut());
            if screen_dc.is_null() {
                return Err("GetDC failed".to_string());
            }
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_null() {
                ReleaseDC(ptr::null_mut(), screen_dc);
                return Err("CreateCompatibleDC failed".to_string());
            }
            let bmp = CreateCompatibleBitmap(screen_dc, src_w as i32, src_h as i32);
            if bmp.is_null() {
                DeleteDC(mem_dc);
                ReleaseDC(ptr::null_mut(), screen_dc);
                return Err("CreateCompatibleBitmap failed".to_string());
            }
            let old_obj = SelectObject(mem_dc, bmp);
            let blt_ok = BitBlt(
                mem_dc,
                0,
                0,
                src_w as i32,
                src_h as i32,
                screen_dc,
                origin_x,
                origin_y,
                SRCCOPY | CAPTUREBLT,
            );
            if blt_ok == 0 {
                SelectObject(mem_dc, old_obj);
                DeleteObject(bmp);
                DeleteDC(mem_dc);
                ReleaseDC(ptr::null_mut(), screen_dc);
                return Err(
                    "BitBlt failed (desktop may be locked or on secure UAC screen)".to_string(),
                );
            }

            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = src_w as i32;
            // Negative height requests a top-down DIB so rows match image coordinates.
            bmi.bmiHeader.biHeight = -(src_h as i32);
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;

            let mut buf = vec![0u8; (src_w as usize) * (src_h as usize) * 4];
            let lines = GetDIBits(
                mem_dc,
                bmp,
                0,
                src_h,
                buf.as_mut_ptr() as *mut c_void,
                &mut bmi,
                DIB_RGB_COLORS,
            );

            SelectObject(mem_dc, old_obj);
            DeleteObject(bmp);
            DeleteDC(mem_dc);
            ReleaseDC(ptr::null_mut(), screen_dc);

            if lines == 0 {
                return Err("GetDIBits failed".to_string());
            }
            buf
        };

        let mut rgb = Vec::with_capacity((src_w as usize) * (src_h as usize) * 3);
        for chunk in bgra.as_chunks::<4>().0 {
            rgb.push(chunk[2]);
            rgb.push(chunk[1]);
            rgb.push(chunk[0]);
        }

        let img = RgbImage::from_raw(src_w, src_h, rgb)
            .ok_or_else(|| "Failed to construct RGB image buffer".to_string())?;
        let (out_w, out_h) = fit_dimensions(src_w, src_h, max_width.clamp(640, 3840));
        let final_img = if out_w != src_w || out_h != src_h {
            image::imageops::resize(&img, out_w, out_h, FilterType::Triangle)
        } else {
            img
        };

        let mut jpeg = Vec::with_capacity((out_w as usize) * (out_h as usize) / 4);
        let mut encoder = JpegEncoder::new_with_quality(&mut jpeg, quality.clamp(30, 95));
        encoder
            .encode_image(&final_img)
            .map_err(|e| format!("JPEG encoding failed: {}", e))?;

        let meta = CaptureMeta {
            monitor_id: chosen_id,
            origin_x,
            origin_y,
            source_width: src_w,
            source_height: src_h,
            width: out_w,
            height: out_h,
            scale_factor,
            active_window: fg_title,
            timestamp_ms: Utc::now().timestamp_millis(),
        };

        Ok((jpeg, meta))
    }
}

#[cfg(windows)]
pub use win::{capture_screen, list_monitors};

#[cfg(not(windows))]
pub fn list_monitors() -> Result<Vec<MonitorInfo>, String> {
    Err("Screen capture is currently supported only on Windows".to_string())
}

#[cfg(not(windows))]
pub fn capture_screen(
    _monitor_id: Option<&str>,
    _window_only: bool,
    _max_width: u32,
    _quality: u8,
) -> Result<(Vec<u8>, CaptureMeta), String> {
    Err("Screen capture is currently supported only on Windows".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fit_dimensions_preserves_aspect() {
        assert_eq!(fit_dimensions(2560, 1440, 1600), (1600, 900));
        assert_eq!(fit_dimensions(1280, 720, 1600), (1280, 720));
        assert_eq!(fit_dimensions(3840, 2160, 1920), (1920, 1080));
    }
}
