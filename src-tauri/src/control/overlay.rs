//! Native on-screen Agent Activity & Voice Preview overlay (click-through,
//! topmost, excluded from capture via `WDA_EXCLUDEFROMCAPTURE` so it never
//! pollutes screenshots, WinRT OCR, or `snap-diff`).
//!
//! Renders DPI-aware, 3x-supersampled typography and analytic anti-aliased
//! vector shapes in Veron's obsidian/terracotta/sage design language.

use serde::Serialize;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const DEFAULT_ACTIVE_TTL_MS: u64 = 10_000;
pub const DEFAULT_COOLDOWN_MS: u64 = 1_800;
const DEFAULT_ACTIVE_LABEL: &str = "Controlling PC";
const DEFAULT_OBSERVE_LABEL: &str = "Observing screen";
const DEFAULT_VOICE_LABEL: &str = "Listening…";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OverlayMode {
    Off,
    Active,
    Cooldown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OverlayKind {
    Observe,
    Control,
    Voice,
}

#[derive(Debug, Clone, Serialize)]
pub struct OverlayStatus {
    pub enabled: bool,
    pub edge: bool,
    pub kind: OverlayKind,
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
    kind: OverlayKind,
    mode: OverlayMode,
    label: String,
    partial_label: String,
    voice_level: f32,
    until_ms: u64,
    cooldown_ms: u64,
}

impl Default for OverlayInner {
    fn default() -> Self {
        Self {
            enabled: true,
            edge: true,
            voice_active: false,
            kind: OverlayKind::Control,
            mode: OverlayMode::Off,
            label: String::new(),
            partial_label: String::new(),
            voice_level: 0.0,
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
    if !enabled && !st.voice_active {
        st.mode = OverlayMode::Off;
        st.until_ms = 0;
        st.label.clear();
        st.partial_label.clear();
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
    st.partial_label.clear();
    st.voice_level = 0.0;
}

/// Shows or updates the native click-through overlay pill for active voice
/// dictation, even when Agent Control's overlay toggle is turned off.
pub fn pulse_voice(ttl_ms: u64, label: Option<&str>) {
    let text = label.map(str::trim).unwrap_or("");
    pulse_voice_preview(ttl_ms, text, "", None);
}

/// Shows or updates the voice preview pill with separate committed and live
/// partial transcript segments plus an optional normalized mic RMS level
/// (`0.0..=1.0`) for the equalizer bars.
pub fn pulse_voice_preview(ttl_ms: u64, committed: &str, partial: &str, level: Option<f32>) {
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
    st.kind = OverlayKind::Voice;
    st.mode = OverlayMode::Active;
    st.until_ms = now.saturating_add(ttl);
    st.label = committed.trim().to_string();
    st.partial_label = partial.trim().to_string();
    if let Some(lvl) = level {
        st.voice_level = lvl.clamp(0.0, 1.0);
    }
}

/// Updates only the live microphone RMS level (`0.0..=1.0`) while the voice
/// overlay is active so the equalizer bars respond smoothly in real time.
pub fn set_voice_level(level: f32) {
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if st.voice_active {
        let clamped = level.clamp(0.0, 1.0);
        // Smooth rise/fall envelope.
        st.voice_level = if clamped > st.voice_level {
            st.voice_level * 0.35 + clamped * 0.65
        } else {
            st.voice_level * 0.72 + clamped * 0.28
        };
    }
}

/// Clears a voice dictation overlay pulse without disturbing an off control overlay.
pub fn clear_voice() {
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if st.voice_active {
        st.voice_active = false;
        st.mode = OverlayMode::Off;
        st.until_ms = 0;
        st.label.clear();
        st.partial_label.clear();
        st.voice_level = 0.0;
    }
}

/// Shows or refreshes the native agent overlay in a specific work mode
/// (`OverlayKind::Observe` or `OverlayKind::Control`).
pub fn pulse_agent(kind: OverlayKind, ttl_ms: u64, label: Option<&str>) {
    if kind == OverlayKind::Voice {
        pulse_voice(ttl_ms, label);
        return;
    }
    {
        let st = state().lock().unwrap_or_else(|e| e.into_inner());
        if !st.enabled || st.voice_active {
            return;
        }
    }
    #[cfg(windows)]
    win::ensure_started();

    let now = now_ms();
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if !st.enabled || st.voice_active {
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
    st.kind = kind;
    st.mode = OverlayMode::Active;
    let fallback = match kind {
        OverlayKind::Observe => DEFAULT_OBSERVE_LABEL,
        OverlayKind::Control => DEFAULT_ACTIVE_LABEL,
        OverlayKind::Voice => DEFAULT_VOICE_LABEL,
    };
    st.label = label
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
        .to_string();
    st.partial_label.clear();
}

fn effective_mode(st: &OverlayInner, now: u64) -> (OverlayMode, f32) {
    if !st.enabled && !st.voice_active {
        return (OverlayMode::Off, 0.0);
    }
    match st.mode {
        OverlayMode::Off => (OverlayMode::Off, 0.0),
        OverlayMode::Active => {
            if st.until_ms == 0 || now < st.until_ms {
                (OverlayMode::Active, 1.0)
            } else if !st.voice_active
                && st.cooldown_ms > 0
                && now < st.until_ms.saturating_add(st.cooldown_ms)
            {
                let elapsed = now.saturating_sub(st.until_ms) as f32;
                let frac = (elapsed / st.cooldown_ms.max(1) as f32).clamp(0.0, 1.0);
                // Smooth cubic ease-out fade during cooldown.
                let alpha = (1.0 - frac) * (1.0 - frac);
                (OverlayMode::Cooldown, alpha)
            } else {
                (OverlayMode::Off, 0.0)
            }
        }
        OverlayMode::Cooldown => {
            if st.until_ms > 0 && now >= st.until_ms {
                (OverlayMode::Off, 0.0)
            } else {
                (OverlayMode::Cooldown, 0.65)
            }
        }
    }
}

pub fn get_status() -> OverlayStatus {
    let now = now_ms();
    let st = state().lock().unwrap_or_else(|e| e.into_inner());
    let (mode, _) = effective_mode(&st, now);
    let display_label = if mode == OverlayMode::Off {
        String::new()
    } else if st.kind == OverlayKind::Voice {
        let joined = match (st.label.is_empty(), st.partial_label.is_empty()) {
            (true, true) => DEFAULT_VOICE_LABEL.to_string(),
            (false, true) => st.label.clone(),
            (true, false) => st.partial_label.clone(),
            (false, false) => format!("{} {}", st.label, st.partial_label),
        };
        joined
    } else {
        st.label.clone()
    };
    OverlayStatus {
        enabled: st.enabled,
        edge: st.edge,
        kind: st.kind,
        mode,
        visible: mode != OverlayMode::Off,
        label: display_label,
        running: STARTED.get().is_some(),
    }
}

/// Maps an agent control audit action and active control mode into an overlay
/// work mode (`Observe` vs `Control`) and a concise human-readable status label.
pub fn classify_agent_action(action: &str, is_full_mode: bool) -> (OverlayKind, &'static str) {
    match action {
        "screenshot" => (OverlayKind::Observe, "Capturing screen"),
        "sense" => (OverlayKind::Observe, "Inspecting UI"),
        "ui_tree" => (OverlayKind::Observe, "Reading UI tree"),
        "ocr" => (OverlayKind::Observe, "Reading text"),
        "find_image" => (OverlayKind::Observe, "Scanning screen"),
        "snap_diff" => (OverlayKind::Observe, "Checking changes"),
        "click" | "ui_click" | "ocr_click" | "click_mark" | "click_and_diff" => {
            (OverlayKind::Control, "Clicking UI")
        }
        "type" | "ui_set" => (OverlayKind::Control, "Typing text"),
        "key" => (OverlayKind::Control, "Pressing keys"),
        "move" | "drag" => (OverlayKind::Control, "Moving cursor"),
        "scroll" => (OverlayKind::Control, "Scrolling"),
        "launch" => (OverlayKind::Control, "Launching app"),
        "focus_window" | "window_op" => (OverlayKind::Control, "Managing window"),
        "batch" => (OverlayKind::Control, "Running batch"),
        "browser_start" | "cdp_ws_open" => (OverlayKind::Control, "Browser control"),
        _ => {
            if is_full_mode {
                (OverlayKind::Control, DEFAULT_ACTIVE_LABEL)
            } else {
                (OverlayKind::Observe, DEFAULT_OBSERVE_LABEL)
            }
        }
    }
}

#[cfg(windows)]
mod win {
    use super::{
        effective_mode, now_ms, state, OverlayKind, OverlayMode, DEFAULT_VOICE_LABEL, STARTED,
    };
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
        DT_SINGLELINE, DT_VCENTER, FW_MEDIUM, FW_SEMIBOLD, HBITMAP, HDC, HGDIOBJ,
        OUT_TT_ONLY_PRECIS, TRANSPARENT,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::HiDpi::{
        SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, GetSystemMetrics,
        PeekMessageW, RegisterClassExW, SetWindowDisplayAffinity, SetWindowPos, ShowWindow,
        TranslateMessage, UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW, HTTRANSPARENT, HWND_TOPMOST,
        MSG, PM_REMOVE, SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE,
        SW_SHOWNOACTIVATE, ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE, WM_NCHITTEST, WNDCLASSEXW,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
        WS_POPUP,
    };

    /// Supersampling factor for crisp anti-aliased GDI TrueType text rasterization.
    const TEXT_SS: i32 = 3;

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

    #[derive(Clone, Copy)]
    struct MonitorMetrics {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        scale: f32,
    }

    fn cursor_pos() -> Option<(i32, i32)> {
        let mut pt = POINT { x: 0, y: 0 };
        let ok = unsafe { GetCursorPos(&mut pt) };
        if ok != 0 {
            Some((pt.x, pt.y))
        } else {
            None
        }
    }

    fn query_monitor_at(px: i32, py: i32) -> MonitorMetrics {
        let monitors = crate::control::screen::list_monitors().unwrap_or_default();
        let mon = monitors
            .iter()
            .find(|m| px >= m.x && px < m.x + m.width && py >= m.y && py < m.y + m.height)
            .or_else(|| monitors.iter().find(|m| m.is_primary))
            .or_else(|| monitors.first());
        match mon {
            Some(m) => MonitorMetrics {
                x: m.x,
                y: m.y,
                w: m.width.max(640),
                h: m.height.max(480),
                scale: (m.scale_factor as f32).clamp(1.0, 3.0),
            },
            None => query_primary_monitor(),
        }
    }

    fn query_primary_monitor() -> MonitorMetrics {
        let monitors = crate::control::screen::list_monitors().unwrap_or_default();
        let mon = monitors
            .iter()
            .find(|m| m.is_primary)
            .or_else(|| monitors.first());
        match mon {
            Some(m) => MonitorMetrics {
                x: m.x,
                y: m.y,
                w: m.width.max(640),
                h: m.height.max(480),
                scale: (m.scale_factor as f32).clamp(1.0, 3.0),
            },
            None => MonitorMetrics {
                x: 0,
                y: 0,
                w: unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(640),
                h: unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(480),
                scale: 1.0,
            },
        }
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
            let oa = (a + da * inv).min(1.0);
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

    struct FontSet {
        scale_key: i32,
        body_ss: HGDIOBJ,
        badge_ss: HGDIOBJ,
    }

    impl FontSet {
        fn new(scale: f32) -> Self {
            let scale_key = (scale * 100.0).round() as i32;
            let body_h = (14.5 * scale * TEXT_SS as f32).round() as i32;
            let badge_h = (10.5 * scale * TEXT_SS as f32).round() as i32;
            Self {
                scale_key,
                body_ss: create_font(body_h, FW_MEDIUM as i32),
                badge_ss: create_font(badge_h, FW_SEMIBOLD as i32),
            }
        }
    }

    impl Drop for FontSet {
        fn drop(&mut self) {
            unsafe {
                if !self.body_ss.is_null() {
                    DeleteObject(self.body_ss);
                }
                if !self.badge_ss.is_null() {
                    DeleteObject(self.badge_ss);
                }
            }
        }
    }

    fn create_font(px_height: i32, weight: i32) -> HGDIOBJ {
        let face = wide("Segoe UI");
        unsafe {
            CreateFontW(
                -px_height.max(8),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_TT_ONLY_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                ANTIALIASED_QUALITY as u32,
                0,
                face.as_ptr(),
            )
        }
    }

    /// Measures text using a `TEXT_SS`-supersampled font, returning `(w, h)` in
    /// final physical pixels.
    fn measure_text_ss(text: &str, font_ss: HGDIOBJ) -> (i32, i32) {
        if text.is_empty() {
            return (0, 0);
        }
        unsafe {
            let hdc = GetDC(ptr::null_mut());
            let hdc_mem = CreateCompatibleDC(hdc);
            let old = SelectObject(hdc_mem, font_ss);
            let mut r = RECT {
                left: 0,
                top: 0,
                right: 4000 * TEXT_SS,
                bottom: 240 * TEXT_SS,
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
            let w = ((r.right - r.left).max(0) + TEXT_SS - 1) / TEXT_SS;
            let h = ((r.bottom - r.top).max(0) + TEXT_SS - 1) / TEXT_SS;
            (w, h)
        }
    }

    /// Pre-rasterized anti-aliased alpha mask produced by 3x supersampling.
    struct AlphaMask {
        w: i32,
        h: i32,
        alpha: Vec<u8>,
    }

    impl AlphaMask {
        fn rasterize(text: &str, font_ss: HGDIOBJ) -> Self {
            if text.is_empty() {
                return Self {
                    w: 0,
                    h: 0,
                    alpha: Vec::new(),
                };
            }
            let (tw, th) = measure_text_ss(text, font_ss);
            let out_w = tw + 2;
            let out_h = th + 2;
            let hi_w = out_w * TEXT_SS;
            let hi_h = out_h * TEXT_SS;
            let Some(mut hi) = DibSurface::new(hi_w, hi_h) else {
                return Self {
                    w: 0,
                    h: 0,
                    alpha: Vec::new(),
                };
            };
            hi.clear();
            unsafe {
                let old = SelectObject(hi.hdc_mem, font_ss);
                SetBkMode(hi.hdc_mem, TRANSPARENT as i32);
                SetTextColor(hi.hdc_mem, 0x00FF_FFFF);
                let mut rect = RECT {
                    left: TEXT_SS,
                    top: TEXT_SS,
                    right: hi_w,
                    bottom: hi_h,
                };
                let mut buf: Vec<u16> = text.encode_utf16().collect();
                DrawTextW(
                    hi.hdc_mem,
                    buf.as_mut_ptr(),
                    buf.len() as i32,
                    &mut rect,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );
                SelectObject(hi.hdc_mem, old);
            }

            let src = hi.pixels_mut();
            let hi_w_u = hi_w as usize;
            let ss = TEXT_SS as usize;
            let denom = (ss * ss) as f32 * 255.0;
            let mut alpha = vec![0u8; (out_w as usize) * (out_h as usize)];
            for oy in 0..(out_h as usize) {
                for ox in 0..(out_w as usize) {
                    let mut sum = 0u32;
                    for sy in 0..ss {
                        let row = (oy * ss + sy) * hi_w_u + ox * ss;
                        for sx in 0..ss {
                            let p = src[row + sx];
                            let m = (((p >> 16) & 0xFF) as u8)
                                .max(((p >> 8) & 0xFF) as u8)
                                .max((p & 0xFF) as u8);
                            sum += m as u32;
                        }
                    }
                    if sum > 0 {
                        let cov = (sum as f32 / denom).clamp(0.0, 1.0);
                        // Gentle gamma curve keeps thin TrueType strokes crisp on dark glass.
                        let crisp = cov.powf(0.86);
                        alpha[oy * (out_w as usize) + ox] = (crisp * 255.0).round() as u8;
                    }
                }
            }
            Self {
                w: out_w,
                h: out_h,
                alpha,
            }
        }

        fn blit(
            &self,
            surface: &mut DibSurface,
            x: i32,
            y: i32,
            color: (f32, f32, f32),
            opacity: f32,
        ) {
            if self.w <= 0 || self.h <= 0 || opacity <= 0.001 {
                return;
            }
            let (r, g, b) = color;
            let w_u = self.w as usize;
            let h_u = self.h as usize;
            for py in 0..h_u {
                let row = py * w_u;
                for px in 0..w_u {
                    let m = self.alpha[row + px];
                    if m > 0 {
                        let a = (m as f32 / 255.0) * opacity;
                        surface.blend_px(x + px as i32, y + py as i32, r, g, b, a);
                    }
                }
            }
        }
    }

    /// A styled run on a single wrapped text line.
    struct CachedRun {
        mask: AlphaMask,
        x_offset: i32,
        is_muted: bool,
    }

    struct CachedLine {
        runs: Vec<CachedRun>,
        height: i32,
    }

    struct CachedTextLayout {
        key: (i32, OverlayKind, String, String, i32),
        badge: Option<(AlphaMask, i32, i32)>,
        lines: Vec<CachedLine>,
        text_block_w: i32,
        text_block_h: i32,
    }

    fn truncate_prefix_to_width(text: &str, font_ss: HGDIOBJ, max_w: i32) -> String {
        let (tw, _) = measure_text_ss(text, font_ss);
        if tw <= max_w {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        let mut lo = 1usize;
        let mut hi = chars.len();
        let mut best = String::from("…");
        while lo <= hi {
            let mid = (lo + hi) / 2;
            let suffix: String = chars[chars.len() - mid..].iter().collect();
            let candidate = format!("…{}", suffix.trim_start());
            let (cw, _) = measure_text_ss(&candidate, font_ss);
            if cw <= max_w {
                best = candidate;
                lo = mid + 1;
            } else {
                hi = mid.saturating_sub(1);
                if mid == 0 {
                    break;
                }
            }
        }
        best
    }

    fn truncate_suffix_to_width(text: &str, font_ss: HGDIOBJ, max_w: i32) -> String {
        let (tw, _) = measure_text_ss(text, font_ss);
        if tw <= max_w {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        let mut lo = 1usize;
        let mut hi = chars.len();
        let mut best = String::from("…");
        while lo <= hi {
            let mid = (lo + hi) / 2;
            let prefix: String = chars[..mid].iter().collect();
            let candidate = format!("{}…", prefix.trim_end());
            let (cw, _) = measure_text_ss(&candidate, font_ss);
            if cw <= max_w {
                best = candidate;
                lo = mid + 1;
            } else {
                hi = mid.saturating_sub(1);
                if mid == 0 {
                    break;
                }
            }
        }
        best
    }

    /// Word-wraps `(committed, partial)` into at most 2 lines, keeping the
    /// latest spoken tail visible when text exceeds 2 lines.
    fn build_voice_lines(
        committed: &str,
        partial: &str,
        font_ss: HGDIOBJ,
        max_line_w: i32,
        line_gap: i32,
    ) -> (Vec<CachedLine>, i32, i32) {
        if committed.is_empty() && partial.is_empty() {
            let mask = AlphaMask::rasterize(DEFAULT_VOICE_LABEL, font_ss);
            let w = mask.w;
            let h = mask.h;
            let line = CachedLine {
                runs: vec![CachedRun {
                    mask,
                    x_offset: 0,
                    is_muted: true,
                }],
                height: h,
            };
            return (vec![line], w, h);
        }

        // Tokenize into words tagged with committed (false) vs partial (true).
        let mut words: Vec<(String, bool)> = Vec::new();
        for w in committed.split_whitespace() {
            words.push((w.to_string(), false));
        }
        for w in partial.split_whitespace() {
            words.push((w.to_string(), true));
        }

        // Build lines greedily from left to right; if > 2 lines, drop oldest
        // lines and prefix line 1 with `…`.
        let mut raw_lines: Vec<Vec<(String, bool)>> = Vec::new();
        let mut cur: Vec<(String, bool)> = Vec::new();
        let mut cur_str = String::new();
        for (word, is_partial) in words {
            let next_str = if cur_str.is_empty() {
                word.clone()
            } else {
                format!("{cur_str} {word}")
            };
            let (nw, _) = measure_text_ss(&next_str, font_ss);
            if !cur.is_empty() && nw > max_line_w {
                raw_lines.push(cur);
                cur = vec![(word.clone(), is_partial)];
                cur_str = word;
            } else {
                cur.push((word, is_partial));
                cur_str = next_str;
            }
        }
        if !cur.is_empty() {
            raw_lines.push(cur);
        }

        let ellipsize_first = raw_lines.len() > 2;
        if raw_lines.len() > 2 {
            let start = raw_lines.len() - 2;
            raw_lines = raw_lines.split_off(start);
        }

        let (space_w, _) = measure_text_ss(" ", font_ss);
        let space_w = space_w.max(3);
        let mut out_lines = Vec::with_capacity(raw_lines.len());
        let mut max_w = 0i32;
        let mut total_h = 0i32;

        for (idx, line_words) in raw_lines.into_iter().enumerate() {
            // Merge contiguous tokens with the same muted flag into runs.
            let mut merged: Vec<(String, bool)> = Vec::new();
            for (w, is_muted) in line_words {
                if let Some((last_text, last_muted)) = merged.last_mut() {
                    if *last_muted == is_muted {
                        last_text.push(' ');
                        last_text.push_str(&w);
                        continue;
                    }
                }
                merged.push((w, is_muted));
            }
            if idx == 0 && ellipsize_first {
                if let Some((first_text, _)) = merged.first_mut() {
                    *first_text = format!("… {first_text}");
                }
            }
            // Guard against a single ultra-long word exceeding max_line_w.
            if merged.len() == 1 {
                let (ref mut txt, _) = merged[0];
                *txt = truncate_prefix_to_width(txt, font_ss, max_line_w);
            }

            let mut runs = Vec::with_capacity(merged.len());
            let mut x_off = 0i32;
            let mut lh = 0i32;
            for (run_idx, (txt, is_muted)) in merged.into_iter().enumerate() {
                if run_idx > 0 {
                    x_off += space_w;
                }
                let mask = AlphaMask::rasterize(&txt, font_ss);
                let rw = mask.w;
                let rh = mask.h;
                runs.push(CachedRun {
                    mask,
                    x_offset: x_off,
                    is_muted,
                });
                x_off += (rw - 2).max(0);
                lh = lh.max(rh);
            }
            let lw = x_off + 2;
            max_w = max_w.max(lw);
            if idx > 0 {
                total_h += line_gap;
            }
            total_h += lh;
            out_lines.push(CachedLine { runs, height: lh });
        }

        (out_lines, max_w, total_h)
    }

    fn ensure_text_layout<'a>(
        cache: &'a mut Option<CachedTextLayout>,
        fonts: &FontSet,
        kind: OverlayKind,
        label: &str,
        partial: &str,
        max_text_w: i32,
        scale: f32,
    ) -> &'a CachedTextLayout {
        let key = (
            fonts.scale_key,
            kind,
            label.to_string(),
            partial.to_string(),
            max_text_w,
        );
        let hit = cache.as_ref().is_some_and(|c| c.key == key);
        if !hit {
            let line_gap = (2.0 * scale).round() as i32;
            let (badge, lines, text_block_w, text_block_h) = match kind {
                OverlayKind::Voice => {
                    let (lines, w, h) =
                        build_voice_lines(label, partial, fonts.body_ss, max_text_w, line_gap);
                    (None, lines, w, h)
                }
                OverlayKind::Observe | OverlayKind::Control => {
                    let badge_text = match kind {
                        OverlayKind::Observe => "OBSERVE",
                        OverlayKind::Control => "AGENT",
                        OverlayKind::Voice => "",
                    };
                    let badge_mask = AlphaMask::rasterize(badge_text, fonts.badge_ss);
                    let bw = badge_mask.w;
                    let bh = badge_mask.h;
                    let badge_total_w = bw + (14.0 * scale).round() as i32;
                    let body_max_w = (max_text_w - badge_total_w - (10.0 * scale).round() as i32)
                        .max((100.0 * scale).round() as i32);
                    let trimmed = truncate_suffix_to_width(label, fonts.body_ss, body_max_w);
                    let body_mask = AlphaMask::rasterize(&trimmed, fonts.body_ss);
                    let lw = body_mask.w;
                    let lh = body_mask.h;
                    let line = CachedLine {
                        runs: vec![CachedRun {
                            mask: body_mask,
                            x_offset: 0,
                            is_muted: false,
                        }],
                        height: lh,
                    };
                    (Some((badge_mask, bw, bh)), vec![line], lw, lh)
                }
            };
            *cache = Some(CachedTextLayout {
                key,
                badge,
                lines,
                text_block_w,
                text_block_h,
            });
        }
        cache.as_ref().unwrap()
    }

    #[inline]
    fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
        let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    #[inline]
    fn sdf_round_rect(x: f32, y: f32, cx: f32, cy: f32, hw: f32, hh: f32, rad: f32) -> f32 {
        let rad = rad.min(hw).min(hh);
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

    /// Signed distance to a closed 2D polygon (negative inside, positive outside).
    fn sdf_polygon(px: f32, py: f32, verts: &[(f32, f32)]) -> f32 {
        let n = verts.len();
        let mut d2 = f32::MAX;
        let mut s = 1.0f32;
        let mut j = n - 1;
        for i in 0..n {
            let (vx, vy) = verts[i];
            let (wx, wy) = verts[j];
            let ex = wx - vx;
            let ey = wy - vy;
            let pxv = px - vx;
            let pyv = py - vy;
            let denom = ex * ex + ey * ey;
            let t = if denom > 1e-8 {
                ((pxv * ex + pyv * ey) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let bx = pxv - ex * t;
            let by = pyv - ey * t;
            d2 = d2.min(bx * bx + by * by);

            let c0 = py >= vy;
            let c1 = py < wy;
            let c2 = ex * pyv > ey * pxv;
            if (c0 && c1 && c2) || (!c0 && !c1 && !c2) {
                s = -s;
            }
            j = i;
        }
        s * d2.sqrt()
    }

    /// Draws the branded Veron double-chevron vector icon with analytic AA and
    /// smooth cascade motion.
    #[allow(clippy::too_many_arguments)]
    fn draw_veron_chevron(
        surface: &mut DibSurface,
        cx: f32,
        cy: f32,
        size: f32,
        col: (f32, f32, f32),
        t_sec: f32,
        animated: bool,
        master_alpha: f32,
    ) {
        // Coordinates normalized to [0..1] from VeronStatusIndicator.tsx (256x260 viewBox).
        const UPPER: [(f32, f32); 6] = [
            (16.0 / 256.0, 18.0 / 260.0),
            (72.0 / 256.0, 18.0 / 260.0),
            (128.0 / 256.0, 74.0 / 260.0),
            (184.0 / 256.0, 18.0 / 260.0),
            (240.0 / 256.0, 18.0 / 260.0),
            (128.0 / 256.0, 130.0 / 260.0),
        ];
        const LOWER: [(f32, f32); 6] = [
            (32.0 / 256.0, 146.0 / 260.0),
            (80.0 / 256.0, 146.0 / 260.0),
            (128.0 / 256.0, 194.0 / 260.0),
            (176.0 / 256.0, 146.0 / 260.0),
            (224.0 / 256.0, 146.0 / 260.0),
            (128.0 / 256.0, 242.0 / 260.0),
        ];

        let (upper_dy, upper_a, lower_dy, lower_a) = if animated {
            let phase = (t_sec * 1.15).fract();
            let u_wave = (phase * std::f32::consts::TAU).sin().max(0.0);
            let l_wave = (((phase + 0.62).fract()) * std::f32::consts::TAU)
                .sin()
                .max(0.0);
            (
                u_wave * 0.08 * size,
                lerp(0.55, 1.0, u_wave),
                l_wave * 0.08 * size,
                lerp(0.42, 1.0, l_wave),
            )
        } else {
            let breathe = 0.5 + 0.5 * (t_sec * 2.2).sin();
            (
                0.0,
                lerp(0.75, 1.0, breathe),
                0.0,
                lerp(0.60, 0.92, breathe),
            )
        };

        let ox = cx - size * 0.5;
        let oy = cy - size * 0.5;

        let map_verts = |src: &[(f32, f32); 6], dy: f32| -> [(f32, f32); 6] {
            let mut out = [(0.0, 0.0); 6];
            for (i, &(nx, ny)) in src.iter().enumerate() {
                out[i] = (ox + nx * size, oy + ny * size + dy);
            }
            out
        };
        let u_verts = map_verts(&UPPER, upper_dy);
        let l_verts = map_verts(&LOWER, lower_dy);

        let min_x = (ox - 2.0).floor() as i32;
        let max_x = (ox + size + 2.0).ceil() as i32;
        let min_y = (oy - 2.0).floor() as i32;
        let max_y = (oy + size + 4.0).ceil() as i32;

        for y in min_y..=max_y {
            let fy = y as f32 + 0.5;
            for x in min_x..=max_x {
                let fx = x as f32 + 0.5;
                let du = sdf_polygon(fx, fy, &u_verts);
                let cu = smoothstep(0.6, -0.6, du);
                if cu > 0.001 {
                    surface.blend_px(x, y, col.0, col.1, col.2, cu * upper_a * master_alpha);
                }
                let dl = sdf_polygon(fx, fy, &l_verts);
                let cl = smoothstep(0.6, -0.6, dl);
                if cl > 0.001 {
                    surface.blend_px(x, y, col.0, col.1, col.2, cl * lower_a * master_alpha);
                }
            }
        }
    }

    /// Draws a crisp 5-bar voice equalizer driven by live mic RMS + smooth wave.
    #[allow(clippy::too_many_arguments)]
    fn draw_voice_waveform(
        surface: &mut DibSurface,
        cx: f32,
        cy: f32,
        scale: f32,
        col: (f32, f32, f32),
        t_sec: f32,
        level: f32,
        master_alpha: f32,
    ) {
        const WEIGHTS: [f32; 5] = [0.55, 0.85, 1.0, 0.82, 0.52];
        const PHASES: [f32; 5] = [0.0, 1.25, 2.5, 3.75, 5.0];
        let bar_w = (2.3 * scale).max(2.0);
        let gap = 2.4 * scale;
        let pitch = bar_w + gap;
        let total_w = bar_w * 5.0 + gap * 4.0;
        let start_x = cx - total_w * 0.5 + bar_w * 0.5;
        let min_h = 4.2 * scale;
        let max_h = 16.5 * scale;

        let energy = (level * 1.45).clamp(0.0, 1.0);
        let min_y = (cy - max_h * 0.5 - 2.0).floor() as i32;
        let max_y = (cy + max_h * 0.5 + 2.0).ceil() as i32;

        for i in 0..5 {
            let bx = start_x + i as f32 * pitch;
            let idle = 0.5 + 0.5 * (t_sec * 4.6 + PHASES[i]).sin();
            let active_osc = 0.5 + 0.5 * (t_sec * 11.5 + PHASES[i] * 1.3).sin();
            let h_frac = lerp(0.14 + idle * 0.22, 0.35 + active_osc * 0.65, energy) * WEIGHTS[i];
            let bh = lerp(min_h, max_h, h_frac.clamp(0.0, 1.0));
            let hw = bar_w * 0.5;
            let hh = bh * 0.5;
            let rad = hw;

            let x0 = (bx - hw - 1.5).floor() as i32;
            let x1 = (bx + hw + 1.5).ceil() as i32;
            for y in min_y..=max_y {
                let fy = y as f32 + 0.5;
                for x in x0..=x1 {
                    let fx = x as f32 + 0.5;
                    let d = sdf_round_rect(fx, fy, bx, cy, hw, hh, rad);
                    let cov = smoothstep(0.55, -0.55, d);
                    if cov > 0.001 {
                        let a = lerp(0.75, 1.0, h_frac) * cov * master_alpha;
                        surface.blend_px(x, y, col.0, col.1, col.2, a);
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_pill(
        hwnd: HWND,
        mon: MonitorMetrics,
        anchor: Option<(i32, i32)>,
        kind: OverlayKind,
        mode: OverlayMode,
        master_alpha: f32,
        label: &str,
        partial: &str,
        voice_level: f32,
        t_sec: f32,
        surface_cache: &mut Option<DibSurface>,
        fonts: &FontSet,
        text_cache: &mut Option<CachedTextLayout>,
    ) {
        let scale = mon.scale;
        let pad_x = (16.0 * scale).round() as i32;
        let pad_top = (10.0 * scale).round() as i32;
        let pad_bottom = (20.0 * scale).round() as i32;

        let max_pill_w = ((mon.w as f32 * 0.56).min(560.0 * scale)).max(240.0 * scale) as i32;
        let left_icon_w = match kind {
            OverlayKind::Voice => (24.0 * scale).round() as i32,
            OverlayKind::Observe | OverlayKind::Control => (16.0 * scale).round() as i32,
        };
        let pad_inner_l = (14.0 * scale).round() as i32;
        let pad_inner_r = (16.0 * scale).round() as i32;
        let icon_gap = (11.0 * scale).round() as i32;
        let divider_extra = if kind == OverlayKind::Voice {
            (10.0 * scale).round() as i32
        } else {
            0
        };
        let max_text_w =
            (max_pill_w - pad_inner_l - left_icon_w - icon_gap - divider_extra - pad_inner_r)
                .max((120.0 * scale).round() as i32);

        let layout = ensure_text_layout(text_cache, fonts, kind, label, partial, max_text_w, scale);

        let badge_pad_x = (7.0 * scale).round() as i32;
        let badge_pad_y = (2.5 * scale).round() as i32;
        let badge_gap = (9.0 * scale).round() as i32;
        let badge_slot_w = match &layout.badge {
            Some((_, bw, _)) => *bw + badge_pad_x * 2 + badge_gap,
            None => 0,
        };

        let content_w = left_icon_w + icon_gap + divider_extra + badge_slot_w + layout.text_block_w;
        let min_pill_w = (128.0 * scale).round() as i32;
        let pill_w = (pad_inner_l + content_w + pad_inner_r).clamp(min_pill_w, max_pill_w);

        let single_line_h = (36.0 * scale).round() as i32;
        let pad_v = (9.0 * scale).round() as i32;
        let pill_h = if layout.lines.len() > 1 {
            (layout.text_block_h + pad_v * 2).max((52.0 * scale).round() as i32)
        } else {
            single_line_h.max(layout.text_block_h + (14.0 * scale).round() as i32)
        };

        let surf_w = pill_w + pad_x * 2;
        let surf_h = pill_h + pad_top + pad_bottom;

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

        // Veron semantic palette (matches src/index.css):
        //   Control / Voice: terracotta #d97757 -> #e89274
        //   Observe:         sage green #87a26a -> #9bb87c
        //   Cooldown:        warm amber #c8a258 (smooth calm fade)
        let accent = match (kind, mode) {
            (_, OverlayMode::Cooldown) => (0.784, 0.635, 0.345),
            (OverlayKind::Observe, _) => {
                let b = 0.5 + 0.5 * (t_sec * 2.0).sin();
                (
                    lerp(0.51, 0.60, b),
                    lerp(0.635, 0.725, b),
                    lerp(0.415, 0.49, b),
                )
            }
            (OverlayKind::Control, _) | (OverlayKind::Voice, _) => {
                let b = 0.5 + 0.5 * (t_sec * 2.4).sin();
                (
                    lerp(0.851, 0.910, b),
                    lerp(0.467, 0.565, b),
                    lerp(0.341, 0.435, b),
                )
            }
        };

        let cx = surf_w as f32 * 0.5;
        let cy = pad_top as f32 + pill_h as f32 * 0.5;
        let hw = pill_w as f32 * 0.5;
        let hh = pill_h as f32 * 0.5;
        let rad = if layout.lines.len() > 1 {
            (14.0 * scale).min(hh)
        } else {
            hh
        };

        let shadow_dy = 3.5 * scale;
        let shadow_sigma = 7.2 * scale;
        let border_w = (1.0 * scale).max(1.0);
        let icon_cx = pad_x as f32 + pad_inner_l as f32 + left_icon_w as f32 * 0.5;
        let icon_cy = cy;
        let glow_r = 32.0 * scale;

        // Pass 1: ambient drop shadow, obsidian glass body, inner sheen & hairline border.
        for y in 0..surf_h {
            let fy = y as f32 + 0.5;
            let v_grad = ((fy - (cy - hh)) / (pill_h as f32)).clamp(0.0, 1.0);
            for x in 0..surf_w {
                let fx = x as f32 + 0.5;
                let d = sdf_round_rect(fx, fy, cx, cy, hw, hh, rad);

                // Soft Gaussian drop shadow beneath the pill.
                let sd = sdf_round_rect(fx, fy - shadow_dy, cx, cy, hw, hh, rad);
                if d > -1.0 && sd < shadow_sigma * 2.8 {
                    let dist = sd.max(0.0);
                    let g = (-(dist * dist) / (2.0 * shadow_sigma * shadow_sigma)).exp();
                    let sa = g * 0.42 * master_alpha;
                    if sa > 0.002 {
                        surface.blend_px(x, y, 0.0, 0.0, 0.0, sa);
                    }
                }

                // Glass body fill.
                let fill_cov = smoothstep(0.55, -0.55, d);
                if fill_cov > 0.001 {
                    let bg_r = lerp(0.130, 0.086, v_grad);
                    let bg_g = lerp(0.128, 0.084, v_grad);
                    let bg_b = lerp(0.120, 0.078, v_grad);
                    surface.blend_px(x, y, bg_r, bg_g, bg_b, 0.94 * fill_cov * master_alpha);

                    // Subtle accent wash behind the left icon, cleanly clipped to pill interior.
                    let dx = fx - icon_cx;
                    let dy = fy - icon_cy;
                    let id = (dx * dx + dy * dy).sqrt();
                    if id < glow_r {
                        let u = 1.0 - id / glow_r;
                        surface.blend_px(
                            x,
                            y,
                            accent.0,
                            accent.1,
                            accent.2,
                            u * u * 0.13 * fill_cov * master_alpha,
                        );
                    }

                    // Faint top inner highlight for tactile glass edge.
                    if v_grad < 0.35 && d > -(border_w + 1.2 * scale) && d < -border_w * 0.4 {
                        let spec = (1.0 - v_grad / 0.35) * 0.065 * fill_cov * master_alpha;
                        surface.blend_px(x, y, 0.98, 0.976, 0.96, spec);
                    }

                    // Crisp 1px hairline border (warm ivory tinted with active mode accent).
                    let inner_cov = smoothstep(0.55, -0.55, d + border_w);
                    let ring = (fill_cov - inner_cov).clamp(0.0, 1.0);
                    if ring > 0.001 {
                        let br = lerp(0.98, accent.0, 0.42);
                        let bg = lerp(0.976, accent.1, 0.42);
                        let bb = lerp(0.96, accent.2, 0.42);
                        let ba = lerp(0.36, 0.22, v_grad) * ring * master_alpha;
                        surface.blend_px(x, y, br, bg, bb, ba);
                    }
                }
            }
        }

        // Pass 2: left vector icon.
        match kind {
            OverlayKind::Voice => {
                draw_voice_waveform(
                    surface,
                    icon_cx,
                    icon_cy,
                    scale,
                    accent,
                    t_sec,
                    voice_level,
                    master_alpha,
                );
                // Hairline vertical divider between waveform and transcript.
                let div_x = (pad_x + pad_inner_l + left_icon_w + icon_gap / 2) as f32;
                let div_hh = (pill_h as f32 * 0.24).min(11.0 * scale);
                let x0 = (div_x - 1.0).floor() as i32;
                let x1 = (div_x + 1.0).ceil() as i32;
                let y0 = (cy - div_hh - 1.0).floor() as i32;
                let y1 = (cy + div_hh + 1.0).ceil() as i32;
                for y in y0..=y1 {
                    let fy = y as f32 + 0.5;
                    for x in x0..=x1 {
                        let fx = x as f32 + 0.5;
                        let d = sdf_round_rect(fx, fy, div_x, cy, 0.5 * scale, div_hh, 0.5 * scale);
                        let cov = smoothstep(0.55, -0.55, d);
                        if cov > 0.001 {
                            surface.blend_px(x, y, 0.98, 0.976, 0.96, 0.14 * cov * master_alpha);
                        }
                    }
                }
            }
            OverlayKind::Observe | OverlayKind::Control => {
                draw_veron_chevron(
                    surface,
                    icon_cx,
                    icon_cy,
                    14.5 * scale,
                    accent,
                    t_sec,
                    kind == OverlayKind::Control && mode == OverlayMode::Active,
                    master_alpha,
                );
            }
        }

        // Pass 3: optional agent mode badge chip (`OBSERVE` / `AGENT`).
        let mut cursor_x = pad_x + pad_inner_l + left_icon_w + icon_gap + divider_extra;
        if let Some((badge_mask, bw, bh)) = &layout.badge {
            let chip_w = (*bw + badge_pad_x * 2) as f32;
            let chip_h = (*bh + badge_pad_y * 2).max((18.0 * scale).round() as i32) as f32;
            let chip_cx = cursor_x as f32 + chip_w * 0.5;
            let chip_cy = cy;
            let chip_rad = 5.5 * scale;
            let chip_bw = (1.0 * scale).max(1.0);

            let x0 = (chip_cx - chip_w * 0.5 - 1.5).floor() as i32;
            let x1 = (chip_cx + chip_w * 0.5 + 1.5).ceil() as i32;
            let y0 = (chip_cy - chip_h * 0.5 - 1.5).floor() as i32;
            let y1 = (chip_cy + chip_h * 0.5 + 1.5).ceil() as i32;
            for y in y0..=y1 {
                let fy = y as f32 + 0.5;
                for x in x0..=x1 {
                    let fx = x as f32 + 0.5;
                    let d = sdf_round_rect(
                        fx,
                        fy,
                        chip_cx,
                        chip_cy,
                        chip_w * 0.5,
                        chip_h * 0.5,
                        chip_rad,
                    );
                    let fc = smoothstep(0.55, -0.55, d);
                    if fc > 0.001 {
                        surface.blend_px(
                            x,
                            y,
                            accent.0,
                            accent.1,
                            accent.2,
                            0.14 * fc * master_alpha,
                        );
                        let ic = smoothstep(0.55, -0.55, d + chip_bw);
                        let ring = (fc - ic).clamp(0.0, 1.0);
                        if ring > 0.001 {
                            surface.blend_px(
                                x,
                                y,
                                accent.0,
                                accent.1,
                                accent.2,
                                0.34 * ring * master_alpha,
                            );
                        }
                    }
                }
            }

            let bx = cursor_x + badge_pad_x;
            let by = (cy - *bh as f32 * 0.5).round() as i32;
            // Brightened accent tint for crisp legibility on dark chip.
            let tr = lerp(accent.0, 1.0, 0.25);
            let tg = lerp(accent.1, 1.0, 0.25);
            let tb = lerp(accent.2, 1.0, 0.25);
            badge_mask.blit(surface, bx, by, (tr, tg, tb), 0.96 * master_alpha);
            cursor_x += chip_w.round() as i32 + badge_gap;
        }

        // Pass 4: crisp 3x-supersampled text lines.
        let line_gap = (2.0 * scale).round() as i32;
        let mut ty = (cy - layout.text_block_h as f32 * 0.5).round() as i32;
        for (idx, line) in layout.lines.iter().enumerate() {
            if idx > 0 {
                ty += line_gap;
            }
            for run in &line.runs {
                let (color, op) = if run.is_muted {
                    // Warm muted ivory (#b0aea5) for live partial speech / idle listening.
                    ((0.70, 0.69, 0.65), 0.84 * master_alpha)
                } else {
                    // Warm bright ivory (#faf9f5) for committed words & active action label.
                    ((0.980, 0.976, 0.961), 0.97 * master_alpha)
                };
                run.mask
                    .blit(surface, cursor_x + run.x_offset, ty, color, op);
            }
            ty += line.height;
        }

        let edge_margin = (12.0 * scale).round() as i32;
        let (dst_x, dst_y) = if let Some((ax, ay)) = anchor {
            let gap_above = (18.0 * scale).round() as i32;
            let gap_below = (24.0 * scale).round() as i32;
            let min_left = mon.x + edge_margin;
            let max_left = (mon.x + mon.w - edge_margin - pill_w).max(min_left);
            let pill_left = (ax - pill_w / 2).clamp(min_left, max_left);

            let min_top = mon.y + edge_margin;
            let max_top = (mon.y + mon.h - edge_margin - pill_h).max(min_top);
            let above_top = ay - gap_above - pill_h;
            let pill_top = if above_top >= min_top {
                above_top
            } else {
                (ay + gap_below).clamp(min_top, max_top)
            };
            (pill_left - pad_x, pill_top - pad_top)
        } else {
            let dst_x = mon.x + (mon.w - surf_w) / 2;
            let dst_y = mon.y + (edge_margin - pad_top).max(0);
            (dst_x, dst_y)
        };
        surface.present(hwnd, dst_x, dst_y);
    }

    fn render_edge_strips(
        edges: &[HWND; 4], // top, bottom, left, right
        mon: MonitorMetrics,
        kind: OverlayKind,
        mode: OverlayMode,
        master_alpha: f32,
        t_sec: f32,
        edge_cache: &mut [Option<DibSurface>; 4],
    ) {
        let scale = mon.scale;
        let base_thick = match kind {
            OverlayKind::Observe => 10.0,
            _ => 13.0,
        };
        let thick = (base_thick * scale).round() as i32;

        let (col, base_a) = match (kind, mode) {
            (_, OverlayMode::Cooldown) => ((0.784, 0.635, 0.345), 0.16 * master_alpha),
            (OverlayKind::Observe, _) => {
                let w = 0.5 + 0.5 * (t_sec * 2.0).sin();
                (
                    (
                        lerp(0.50, 0.58, w),
                        lerp(0.63, 0.72, w),
                        lerp(0.41, 0.48, w),
                    ),
                    lerp(0.11, 0.19, w) * master_alpha,
                )
            }
            _ => {
                let w = 0.5 + 0.5 * (t_sec * 2.6).sin();
                (
                    (
                        lerp(0.85, 0.91, w),
                        lerp(0.46, 0.56, w),
                        lerp(0.34, 0.43, w),
                    ),
                    lerp(0.14, 0.25, w) * master_alpha,
                )
            }
        };

        let specs = [
            (mon.x, mon.y, mon.w, thick, 0),                 // top
            (mon.x, mon.y + mon.h - thick, mon.w, thick, 1), // bottom
            (mon.x, mon.y, thick, mon.h, 2),                 // left
            (mon.x + mon.w - thick, mon.y, thick, mon.h, 3), // right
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
                    let a = (fall * fall * fall * base_a).clamp(0.0, 1.0);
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

        let mut mon = query_primary_monitor();
        let mut last_mon_refresh = Instant::now();
        let mut fonts = FontSet::new(mon.scale);
        let mut text_cache: Option<CachedTextLayout> = None;
        let mut surface_cache: Option<DibSurface> = None;
        let mut edge_cache: [Option<DibSurface>; 4] = [None, None, None, None];
        let mut voice_anchor: Option<(i32, i32, MonitorMetrics)> = None;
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
            let (kind, mode, master_alpha, label, partial, voice_level, show_edge) = {
                let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
                let (eff, alpha) = effective_mode(&st, now);
                if eff == OverlayMode::Off && st.mode != OverlayMode::Off {
                    st.mode = OverlayMode::Off;
                    st.voice_active = false;
                    st.until_ms = 0;
                    st.label.clear();
                    st.partial_label.clear();
                    st.voice_level = 0.0;
                }
                (
                    st.kind,
                    eff,
                    alpha,
                    st.label.clone(),
                    st.partial_label.clone(),
                    st.voice_level,
                    st.edge && st.kind != OverlayKind::Voice,
                )
            };

            if mode == OverlayMode::Off || master_alpha <= 0.005 {
                voice_anchor = None;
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
                std::thread::sleep(Duration::from_millis(80));
                continue;
            }

            if last_mon_refresh.elapsed() >= Duration::from_secs(2) {
                mon = query_primary_monitor();
                last_mon_refresh = Instant::now();
            }

            let (active_mon, anchor) = if kind == OverlayKind::Voice {
                let (ax, ay, amon) = match voice_anchor {
                    Some(v) => v,
                    None => {
                        let (cx, cy) =
                            cursor_pos().unwrap_or((mon.x + mon.w / 2, mon.y + mon.h / 2));
                        let amon = query_monitor_at(cx, cy);
                        let v = (cx, cy, amon);
                        voice_anchor = Some(v);
                        v
                    }
                };
                (amon, Some((ax, ay)))
            } else {
                voice_anchor = None;
                (mon, None)
            };

            let next_scale_key = (active_mon.scale * 100.0).round() as i32;
            if next_scale_key != fonts.scale_key {
                fonts = FontSet::new(active_mon.scale);
                text_cache = None;
            }

            let t_sec = start.elapsed().as_secs_f32();
            render_pill(
                hwnd,
                active_mon,
                anchor,
                kind,
                mode,
                master_alpha,
                &label,
                &partial,
                voice_level,
                t_sec,
                &mut surface_cache,
                &fonts,
                &mut text_cache,
            );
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
                render_edge_strips(
                    &edge_hwnds,
                    mon,
                    kind,
                    mode,
                    master_alpha,
                    t_sec,
                    &mut edge_cache,
                );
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

            std::thread::sleep(Duration::from_millis(33));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_state_respects_enable_modes_and_off() {
        set_off();
        set_enabled(true);
        set_edge(true);

        pulse_agent(OverlayKind::Observe, 5000, Some("Inspecting UI"));
        let st = get_status();
        assert!(st.enabled);
        assert!(st.edge);
        assert_eq!(st.kind, OverlayKind::Observe);
        assert_eq!(st.mode, OverlayMode::Active);
        assert_eq!(st.label, "Inspecting UI");

        pulse_agent(OverlayKind::Control, 5000, Some("Clicking UI"));
        let st = get_status();
        assert_eq!(st.kind, OverlayKind::Control);
        assert_eq!(st.label, "Clicking UI");

        set_edge(false);
        assert!(!get_status().edge);
        set_edge(true);

        set_off();
        assert_eq!(get_status().mode, OverlayMode::Off);
        assert!(!get_status().visible);

        // Voice preview works even when agent control overlay is disabled.
        set_enabled(false);
        pulse_agent(OverlayKind::Control, 5000, Some("Should stay off"));
        assert_eq!(get_status().mode, OverlayMode::Off);

        pulse_voice_preview(5000, "hello", "world", Some(0.6));
        let st = get_status();
        assert_eq!(st.kind, OverlayKind::Voice);
        assert_eq!(st.mode, OverlayMode::Active);
        assert_eq!(st.label, "hello world");
        clear_voice();
        assert_eq!(get_status().mode, OverlayMode::Off);
    }

    #[test]
    fn classifies_observe_and_control_actions() {
        assert_eq!(
            classify_agent_action("screenshot", true),
            (OverlayKind::Observe, "Capturing screen")
        );
        assert_eq!(
            classify_agent_action("click_mark", true),
            (OverlayKind::Control, "Clicking UI")
        );
        assert_eq!(
            classify_agent_action("unknown", false),
            (OverlayKind::Observe, DEFAULT_OBSERVE_LABEL)
        );
    }
}
