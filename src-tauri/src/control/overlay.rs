//! Native on-screen Agent Activity Indicator overlay (click-through, topmost,
//! excluded from capture via `WDA_EXCLUDEFROMCAPTURE` so it never pollutes
//! screenshots, WinRT OCR, or `snap-diff`).

use serde::Serialize;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const DEFAULT_ACTIVE_TTL_MS: u64 = 10_000;
pub const DEFAULT_COOLDOWN_MS: u64 = 2_500;
const DEFAULT_ACTIVE_LABEL: &str = "Veron Agent Active";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OverlayMode {
    Off,
    Active,
    Cooldown,
}

#[derive(Debug, Clone, Serialize)]
pub struct OverlayStatus {
    pub enabled: bool,
    pub edge: bool,
    pub mode: OverlayMode,
    pub visible: bool,
    pub label: String,
    pub running: bool,
}

#[derive(Debug, Clone)]
struct OverlayInner {
    enabled: bool,
    edge: bool,
    voice_active: bool,
    mode: OverlayMode,
    label: String,
    until_ms: u64,
    cooldown_ms: u64,
}

impl Default for OverlayInner {
    fn default() -> Self {
        Self {
            enabled: true,
            edge: true,
            voice_active: false,
            mode: OverlayMode::Off,
            label: String::new(),
            until_ms: 0,
            cooldown_ms: DEFAULT_COOLDOWN_MS,
        }
    }
}

static STATE: OnceLock<Mutex<OverlayInner>> = OnceLock::new();
static STARTED: OnceLock<bool> = OnceLock::new();

fn state() -> &'static Mutex<OverlayInner> {
    STATE.get_or_init(|| Mutex::new(OverlayInner::default()))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub fn set_enabled(enabled: bool) {
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    st.enabled = enabled;
    if !enabled {
        st.mode = OverlayMode::Off;
        st.until_ms = 0;
        st.label.clear();
    }
}

pub fn set_edge(edge: bool) {
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    st.edge = edge;
}

pub fn set_off() {
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    st.voice_active = false;
    st.mode = OverlayMode::Off;
    st.until_ms = 0;
    st.label.clear();
}

/// Shows the native click-through overlay pill for active voice dictation,
/// even when Agent Control's overlay toggle is turned off.
pub fn pulse_voice(ttl_ms: u64, label: Option<&str>) {
    #[cfg(windows)]
    win::ensure_started();

    let now = now_ms();
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    let ttl = if ttl_ms == 0 {
        DEFAULT_ACTIVE_TTL_MS
    } else {
        ttl_ms
    };
    st.voice_active = true;
    st.mode = OverlayMode::Active;
    st.until_ms = now.saturating_add(ttl);
    st.label = label
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Listening...")
        .to_string();
}

/// Clears a voice dictation overlay pulse without disturbing an off control overlay.
pub fn clear_voice() {
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if st.voice_active {
        st.voice_active = false;
        st.mode = OverlayMode::Off;
        st.until_ms = 0;
        st.label.clear();
    }
}

pub fn pulse_active(ttl_ms: u64, label: Option<&str>) {
    {
        let st = state().lock().unwrap_or_else(|e| e.into_inner());
        if !st.enabled {
            return;
        }
    }
    #[cfg(windows)]
    win::ensure_started();

    let now = now_ms();
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if !st.enabled {
        return;
    }
    let ttl = if ttl_ms == 0 {
        DEFAULT_ACTIVE_TTL_MS
    } else {
        ttl_ms
    };
    let next_until = now.saturating_add(ttl);
    st.until_ms = if st.mode == OverlayMode::Active {
        st.until_ms.max(next_until)
    } else {
        next_until
    };
    st.mode = OverlayMode::Active;
    st.label = label
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_ACTIVE_LABEL)
        .to_string();
}

fn effective_mode(st: &OverlayInner, now: u64) -> OverlayMode {
    if !st.enabled && !st.voice_active {
        return OverlayMode::Off;
    }
    match st.mode {
        OverlayMode::Off => OverlayMode::Off,
        OverlayMode::Active => {
            if st.until_ms == 0 || now < st.until_ms {
                OverlayMode::Active
            } else if st.cooldown_ms > 0 && now < st.until_ms.saturating_add(st.cooldown_ms) {
                OverlayMode::Cooldown
            } else {
                OverlayMode::Off
            }
        }
        OverlayMode::Cooldown => {
            if st.until_ms > 0 && now >= st.until_ms {
                OverlayMode::Off
            } else {
                OverlayMode::Cooldown
            }
        }
    }
}

pub fn get_status() -> OverlayStatus {
    let now = now_ms();
    let st = state().lock().unwrap_or_else(|e| e.into_inner());
    let mode = effective_mode(&st, now);
    OverlayStatus {
        enabled: st.enabled,
        edge: st.edge,
        mode,
        visible: mode != OverlayMode::Off,
        label: if mode == OverlayMode::Off {
            String::new()
        } else {
            st.label.clone()
        },
        running: STARTED.get().is_some(),
    }
}

#[cfg(windows)]
mod win {
    use super::{effective_mode, now_ms, state, OverlayMode, STARTED};
    use std::mem::size_of;
    use std::ptr;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{
        COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
    };
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW,
        GetDC, ReleaseDC, SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER,
        ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
        CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CALCRECT, DT_LEFT, DT_NOPREFIX,
        DT_SINGLELINE, DT_VCENTER, FW_SEMIBOLD, HBITMAP, HDC, HGDIOBJ, OUT_DEFAULT_PRECIS,
        TRANSPARENT,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::HiDpi::{
        SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetSystemMetrics, PeekMessageW,
        RegisterClassExW, SetWindowDisplayAffinity, SetWindowPos, ShowWindow, TranslateMessage,
        UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW, HTTRANSPARENT, HWND_TOPMOST, MSG, PM_REMOVE,
        SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE,
        SW_SHOWNOACTIVATE, ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE, WM_NCHITTEST, WNDCLASSEXW,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
        WS_POPUP,
    };

    pub fn ensure_started() {
        if STARTED.get().is_some() {
            return;
        }
        let _ = STARTED.set(true);
        let _ = std::thread::Builder::new()
            .name("veron-control-overlay".to_string())
            .spawn(run_overlay_loop);
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_NCHITTEST {
            return HTTRANSPARENT as LRESULT;
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    struct DibSurface {
        hdc_mem: HDC,
        hbmp: HBITMAP,
        old_obj: HGDIOBJ,
        bits: *mut u8,
        w: i32,
        h: i32,
    }

    impl DibSurface {
        fn new(w: i32, h: i32) -> Option<Self> {
            let w = w.max(1);
            let h = h.max(1);
            unsafe {
                let hdc_screen = GetDC(ptr::null_mut());
                let hdc_mem = CreateCompatibleDC(hdc_screen);
                let mut bmi: BITMAPINFO = std::mem::zeroed();
                bmi.bmiHeader = BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..std::mem::zeroed()
                };
                let mut raw_bits: *mut std::ffi::c_void = ptr::null_mut();
                let hbmp = CreateDIBSection(
                    hdc_mem,
                    &bmi,
                    DIB_RGB_COLORS,
                    &mut raw_bits,
                    ptr::null_mut(),
                    0,
                );
                ReleaseDC(ptr::null_mut(), hdc_screen);
                if hbmp.is_null() || raw_bits.is_null() {
                    DeleteDC(hdc_mem);
                    return None;
                }
                let old_obj = SelectObject(hdc_mem, hbmp);
                Some(Self {
                    hdc_mem,
                    hbmp,
                    old_obj,
                    bits: raw_bits as *mut u8,
                    w,
                    h,
                })
            }
        }

        fn clear(&mut self) {
            let len = (self.w as usize) * (self.h as usize) * 4;
            unsafe {
                ptr::write_bytes(self.bits, 0, len);
            }
        }

        fn pixels_mut(&mut self) -> &mut [u32] {
            let len = (self.w as usize) * (self.h as usize);
            unsafe { std::slice::from_raw_parts_mut(self.bits as *mut u32, len) }
        }

        #[inline]
        fn blend_px(&mut self, x: i32, y: i32, r: f32, g: f32, b: f32, a: f32) {
            if x < 0 || y < 0 || x >= self.w || y >= self.h || a <= 0.001 {
                return;
            }
            let a = a.min(1.0);
            let idx = (y as usize) * (self.w as usize) + (x as usize);
            let px = self.pixels_mut();
            let dst = px[idx];
            let da = ((dst >> 24) & 0xFF) as f32 / 255.0;
            let dr = ((dst >> 16) & 0xFF) as f32 / 255.0;
            let dg = ((dst >> 8) & 0xFF) as f32 / 255.0;
            let db = (dst & 0xFF) as f32 / 255.0;
            let inv = 1.0 - a;
            let oa = a + da * inv;
            let or = (r * a + dr * inv).min(oa).min(1.0);
            let og = (g * a + dg * inv).min(oa).min(1.0);
            let ob = (b * a + db * inv).min(oa).min(1.0);
            px[idx] = ((oa * 255.0).round() as u32) << 24
                | ((or * 255.0).round() as u32) << 16
                | ((og * 255.0).round() as u32) << 8
                | ((ob * 255.0).round() as u32);
        }

        fn present(&self, hwnd: HWND, x: i32, y: i32) {
            let pt_dst = POINT { x, y };
            let pt_src = POINT { x: 0, y: 0 };
            let size = SIZE {
                cx: self.w,
                cy: self.h,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            unsafe {
                UpdateLayeredWindow(
                    hwnd,
                    ptr::null_mut(),
                    &pt_dst,
                    &size,
                    self.hdc_mem,
                    &pt_src,
                    0 as COLORREF,
                    &blend,
                    ULW_ALPHA,
                );
            }
        }
    }

    impl Drop for DibSurface {
        fn drop(&mut self) {
            unsafe {
                SelectObject(self.hdc_mem, self.old_obj);
                DeleteObject(self.hbmp);
                DeleteDC(self.hdc_mem);
            }
        }
    }

    fn create_font(px_height: i32) -> HGDIOBJ {
        let face = wide("Segoe UI");
        unsafe {
            CreateFontW(
                -px_height,
                0,
                0,
                0,
                FW_SEMIBOLD as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                ANTIALIASED_QUALITY as u32,
                0,
                face.as_ptr(),
            )
        }
    }

    fn measure_text(text: &str, font: HGDIOBJ) -> (i32, i32) {
        if text.is_empty() {
            return (0, 0);
        }
        unsafe {
            let hdc = GetDC(ptr::null_mut());
            let hdc_mem = CreateCompatibleDC(hdc);
            let old = SelectObject(hdc_mem, font);
            let mut r = RECT {
                left: 0,
                top: 0,
                right: 1200,
                bottom: 120,
            };
            let mut buf: Vec<u16> = text.encode_utf16().collect();
            DrawTextW(
                hdc_mem,
                buf.as_mut_ptr(),
                buf.len() as i32,
                &mut r,
                DT_CALCRECT | DT_LEFT | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(hdc_mem, old);
            DeleteDC(hdc_mem);
            ReleaseDC(ptr::null_mut(), hdc);
            ((r.right - r.left).max(0), (r.bottom - r.top).max(0))
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_mask(
        surface: &mut DibSurface,
        text: &str,
        font: HGDIOBJ,
        x: i32,
        y: i32,
        box_w: i32,
        box_h: i32,
        r: f32,
        g: f32,
        b: f32,
        alpha: f32,
    ) {
        if text.is_empty() || box_w <= 0 || box_h <= 0 {
            return;
        }
        let Some(mut mask) = DibSurface::new(box_w, box_h) else {
            return;
        };
        mask.clear();
        unsafe {
            let old = SelectObject(mask.hdc_mem, font);
            SetBkMode(mask.hdc_mem, TRANSPARENT as i32);
            SetTextColor(mask.hdc_mem, 0x00FF_FFFF);
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: box_w,
                bottom: box_h,
            };
            let mut buf: Vec<u16> = text.encode_utf16().collect();
            DrawTextW(
                mask.hdc_mem,
                buf.as_mut_ptr(),
                buf.len() as i32,
                &mut rect,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(mask.hdc_mem, old);
        }
        let mw = mask.w as usize;
        let mh = mask.h as usize;
        let src = mask.pixels_mut();
        for py in 0..mh {
            for px in 0..mw {
                let p = src[py * mw + px];
                let m = (((p >> 16) & 0xFF) as u8)
                    .max(((p >> 8) & 0xFF) as u8)
                    .max((p & 0xFF) as u8);
                if m > 0 {
                    let a = (m as f32 / 255.0) * alpha;
                    surface.blend_px(x + px as i32, y + py as i32, r, g, b, a);
                }
            }
        }
    }

    #[inline]
    fn sdf_round_rect(x: f32, y: f32, cx: f32, cy: f32, hw: f32, hh: f32, rad: f32) -> f32 {
        let dx = (x - cx).abs() - (hw - rad);
        let dy = (y - cy).abs() - (hh - rad);
        let outside = (dx.max(0.0) * dx.max(0.0) + dy.max(0.0) * dy.max(0.0)).sqrt();
        let inside = dx.max(dy).min(0.0);
        outside + inside - rad
    }

    #[inline]
    fn lerp(a: f32, b: f32, t: f32) -> f32 {
        a + (b - a) * t
    }

    fn render_pill(
        hwnd: HWND,
        mode: OverlayMode,
        label: &str,
        t_sec: f32,
        surface_cache: &mut Option<DibSurface>,
        font: HGDIOBJ,
    ) {
        let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(640);
        let pad_glow = 10i32;
        let pill_h = 30i32;
        let max_pill_w = (screen_w * 72 / 100).max(320);
        let max_text_w = (max_pill_w - pill_h - 18).max(80);
        let mut display_label = label.to_string();
        let (mut tw, mut th) = measure_text(&display_label, font);
        if tw > max_text_w {
            let chars: Vec<char> = label.chars().collect();
            let mut keep = chars.len();
            while keep > 1 {
                keep -= 1;
                let suffix: String = chars[chars.len() - keep..].iter().collect();
                let candidate = format!("…{suffix}");
                let (cw, ch) = measure_text(&candidate, font);
                display_label = candidate;
                tw = cw;
                th = ch;
                if cw <= max_text_w {
                    break;
                }
            }
        }
        let pill_w = (pill_h + tw + 18).clamp(110, max_pill_w);
        let surf_w = pill_w + pad_glow * 2;
        let surf_h = pill_h + pad_glow * 2;

        let need_new = match surface_cache {
            Some(s) => s.w != surf_w || s.h != surf_h,
            None => true,
        };
        if need_new {
            *surface_cache = DibSurface::new(surf_w, surf_h);
        }
        let Some(surface) = surface_cache.as_mut() else {
            return;
        };
        surface.clear();

        let (col, glow_mul, rim_alpha) = match mode {
            OverlayMode::Active => {
                let b = 0.5 + 0.5 * (t_sec * 2.2).sin();
                (
                    (
                        lerp(0.14, 0.24, b),
                        lerp(0.78, 0.88, b),
                        lerp(0.42, 0.52, b),
                    ),
                    lerp(0.88, 1.0, b),
                    lerp(0.46, 0.64, b),
                )
            }
            OverlayMode::Cooldown => {
                let raw = 0.5 + 0.5 * (t_sec * 12.0).sin();
                let w = raw * raw * (3.0 - 2.0 * raw);
                (
                    (lerp(0.84, 1.0, w), lerp(0.44, 0.78, w), lerp(0.08, 0.22, w)),
                    lerp(0.25, 1.0, w),
                    lerp(0.20, 0.90, w),
                )
            }
            OverlayMode::Off => ((0.0, 0.0, 0.0), 0.0, 0.0),
        };

        let cx = surf_w as f32 / 2.0;
        let cy = surf_h as f32 / 2.0;
        let hw = pill_w as f32 / 2.0;
        let hh = pill_h as f32 / 2.0;
        let orb_x = pad_glow as f32 + hh;
        let orb_y = cy;
        let orb_r = 5.5f32;
        let bloom_r = 14.0f32;

        for y in 0..surf_h {
            let fy = y as f32 + 0.5;
            for x in 0..surf_w {
                let fx = x as f32 + 0.5;
                let d = sdf_round_rect(fx, fy, cx, cy, hw, hh, hh);
                if d > 0.0 && d < pad_glow as f32 {
                    let u = 1.0 - d / pad_glow as f32;
                    surface.blend_px(x, y, col.0, col.1, col.2, u * u * 0.22 * glow_mul);
                }
                if d <= 0.7 {
                    let aa = (0.7 - d).clamp(0.0, 1.0);
                    surface.blend_px(x, y, 0.075, 0.075, 0.078, 0.88 * aa);
                    if d > -1.6 {
                        let rim = 1.0 - (d.abs() / 1.6).clamp(0.0, 1.0);
                        surface.blend_px(x, y, col.0, col.1, col.2, rim * rim_alpha * aa);
                    }
                }
                let od = ((fx - orb_x) * (fx - orb_x) + (fy - orb_y) * (fy - orb_y)).sqrt();
                if od < bloom_r {
                    let u = 1.0 - od / bloom_r;
                    surface.blend_px(x, y, col.0, col.1, col.2, u * u * 0.40 * glow_mul);
                }
                if od < orb_r + 1.0 {
                    let aa = (orb_r + 1.0 - od).clamp(0.0, 1.0);
                    surface.blend_px(x, y, col.0, col.1, col.2, aa * (0.75 + 0.25 * glow_mul));
                }
                if od < orb_r * 0.5 {
                    let u = 1.0 - od / (orb_r * 0.5);
                    surface.blend_px(x, y, 1.0, 1.0, 1.0, u * 0.75);
                }
            }
        }

        let tx = pad_glow + pill_h + 2;
        let ty = (surf_h - (th + 6)) / 2;
        draw_text_mask(
            surface,
            &display_label,
            font,
            tx,
            ty,
            tw + 8,
            th + 6,
            0.96,
            0.96,
            0.95,
            0.96,
        );

        let dst_x = (screen_w - surf_w) / 2;
        let dst_y = 8 - pad_glow;
        surface.present(hwnd, dst_x, dst_y);
    }

    fn render_edge_strips(
        edges: &[HWND; 4], // top, bottom, left, right
        mode: OverlayMode,
        t_sec: f32,
        edge_cache: &mut [Option<DibSurface>; 4],
    ) {
        let monitors = crate::control::screen::list_monitors().unwrap_or_default();
        let mon = monitors
            .iter()
            .find(|m| m.is_primary)
            .or_else(|| monitors.first());
        let (mx, my, mw, mh, scale) = match mon {
            Some(m) => (
                m.x,
                m.y,
                m.width.max(640),
                m.height.max(480),
                m.scale_factor.max(1.0) as f32,
            ),
            None => (
                0,
                0,
                unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(640),
                unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(480),
                1.0,
            ),
        };

        let thick = (18.0 * scale).round() as i32;
        let (col, base_a) = match mode {
            OverlayMode::Active => {
                let w = 0.5 + 0.5 * (t_sec * 2.8).sin();
                (
                    (
                        lerp(0.20, 0.55, w),
                        lerp(0.78, 0.90, w),
                        lerp(0.45, 0.98, w),
                    ),
                    lerp(0.16, 0.30, w),
                )
            }
            OverlayMode::Cooldown => {
                let raw = 0.5 + 0.5 * (t_sec * 14.0).sin();
                let w = raw * raw * (3.0 - 2.0 * raw);
                (
                    (lerp(0.84, 1.0, w), lerp(0.42, 0.78, w), lerp(0.05, 0.22, w)),
                    lerp(0.08, 0.44, w),
                )
            }
            OverlayMode::Off => ((0.0, 0.0, 0.0), 0.0),
        };

        let specs = [
            (mx, my, mw, thick, 0),              // top
            (mx, my + mh - thick, mw, thick, 1), // bottom
            (mx, my, thick, mh, 2),              // left
            (mx + mw - thick, my, thick, mh, 3), // right
        ];

        for (i, &(sx, sy, sw, sh, dir)) in specs.iter().enumerate() {
            if edges[i].is_null() {
                continue;
            }
            let need_new = match &edge_cache[i] {
                Some(s) => s.w != sw || s.h != sh,
                None => true,
            };
            if need_new {
                edge_cache[i] = DibSurface::new(sw, sh);
            }
            let Some(surf) = edge_cache[i].as_mut() else {
                continue;
            };
            let px = surf.pixels_mut();
            let sw_u = sw as usize;
            let sh_u = sh as usize;
            let thick_f = thick.max(1) as f32;
            for y in 0..sh_u {
                for x in 0..sw_u {
                    let d = match dir {
                        0 => y as f32 / thick_f,
                        1 => (sh_u - 1 - y) as f32 / thick_f,
                        2 => x as f32 / thick_f,
                        _ => (sw_u - 1 - x) as f32 / thick_f,
                    };
                    let fall = (1.0 - d).clamp(0.0, 1.0);
                    let a = (fall * fall * base_a).clamp(0.0, 1.0);
                    let pr = (col.0 * a * 255.0).round() as u32;
                    let pg = (col.1 * a * 255.0).round() as u32;
                    let pb = (col.2 * a * 255.0).round() as u32;
                    let pa = (a * 255.0).round() as u32;
                    px[y * sw_u + x] = (pa << 24) | (pr << 16) | (pg << 8) | pb;
                }
            }
            surf.present(edges[i], sx, sy);
        }
    }

    fn create_overlay_hwnd(class_name: &[u16], title: &[u16], hinst: HINSTANCE) -> HWND {
        let ex_style =
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        unsafe {
            let hwnd = CreateWindowExW(
                ex_style,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                10,
                10,
                ptr::null_mut(),
                ptr::null_mut(),
                hinst,
                ptr::null(),
            );
            if !hwnd.is_null() {
                SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            }
            hwnd
        }
    }

    fn run_overlay_loop() {
        unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let class_name = wide("VeronControlOverlayClass");
        let title = wide("veron-control-overlay");
        let hinst: HINSTANCE = unsafe { GetModuleHandleW(ptr::null()) };
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: ptr::null_mut(),
            hCursor: ptr::null_mut(),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: ptr::null_mut(),
        };
        unsafe {
            RegisterClassExW(&wc);
        }

        let hwnd = create_overlay_hwnd(&class_name, &title, hinst);
        if hwnd.is_null() {
            return;
        }
        let edge_hwnds = [
            create_overlay_hwnd(&class_name, &title, hinst),
            create_overlay_hwnd(&class_name, &title, hinst),
            create_overlay_hwnd(&class_name, &title, hinst),
            create_overlay_hwnd(&class_name, &title, hinst),
        ];

        let font = create_font(14);
        let mut surface_cache: Option<DibSurface> = None;
        let mut edge_cache: [Option<DibSurface>; 4] = [None, None, None, None];
        let mut visible = false;
        let mut edges_visible = false;
        let start = Instant::now();

        loop {
            unsafe {
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }

            let now = now_ms();
            let (mode, label, show_edge) = {
                let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
                let eff = effective_mode(&st, now);
                if eff == OverlayMode::Off && st.mode != OverlayMode::Off {
                    st.mode = OverlayMode::Off;
                    st.until_ms = 0;
                    st.label.clear();
                }
                (eff, st.label.clone(), st.edge && !st.voice_active)
            };

            if mode == OverlayMode::Off {
                if visible {
                    unsafe {
                        ShowWindow(hwnd, SW_HIDE);
                    }
                    visible = false;
                }
                if edges_visible {
                    for &eh in &edge_hwnds {
                        if !eh.is_null() {
                            unsafe {
                                ShowWindow(eh, SW_HIDE);
                            }
                        }
                    }
                    edges_visible = false;
                }
                std::thread::sleep(Duration::from_millis(120));
                continue;
            }

            let t_sec = start.elapsed().as_secs_f32();
            render_pill(hwnd, mode, &label, t_sec, &mut surface_cache, font);
            if !visible {
                unsafe {
                    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
                visible = true;
            }

            if show_edge {
                render_edge_strips(&edge_hwnds, mode, t_sec, &mut edge_cache);
                if !edges_visible {
                    for &eh in &edge_hwnds {
                        if !eh.is_null() {
                            unsafe {
                                ShowWindow(eh, SW_SHOWNOACTIVATE);
                                SetWindowPos(
                                    eh,
                                    HWND_TOPMOST,
                                    0,
                                    0,
                                    0,
                                    0,
                                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                                );
                            }
                        }
                    }
                    edges_visible = true;
                }
            } else if edges_visible {
                for &eh in &edge_hwnds {
                    if !eh.is_null() {
                        unsafe {
                            ShowWindow(eh, SW_HIDE);
                        }
                    }
                }
                edges_visible = false;
            }

            let sleep_ms = if mode == OverlayMode::Cooldown {
                40
            } else {
                70
            };
            std::thread::sleep(Duration::from_millis(sleep_ms));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_state_respects_enable_and_off() {
        set_enabled(true);
        set_edge(true);
        pulse_active(5000, Some("Testing"));
        let st = get_status();
        assert!(st.enabled);
        assert!(st.edge);
        assert_eq!(st.mode, OverlayMode::Active);
        assert_eq!(st.label, "Testing");

        set_edge(false);
        assert!(!get_status().edge);
        set_edge(true);

        set_off();
        assert_eq!(get_status().mode, OverlayMode::Off);
        assert!(!get_status().visible);

        set_enabled(false);
        pulse_active(5000, Some("Should stay off"));
        assert_eq!(get_status().mode, OverlayMode::Off);
    }
}
