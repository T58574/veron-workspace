//! Low-level BGRA screen capture, coordinate grid overlay, template matching
//! (`/find-image`), and in-memory frame diffing (`/snap-diff`, `/click-and-diff`).

use base64::Engine;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, RgbaImage};
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Debug, Clone)]
pub struct BgraFrame {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>, // BGRA8 top-down
}

impl BgraFrame {
    pub fn to_rgba_image(&self) -> Result<RgbaImage, String> {
        let expected = (self.width as usize)
            .saturating_mul(self.height as usize)
            .saturating_mul(4);
        if self.bgra.len() != expected || self.width == 0 || self.height == 0 {
            return Err(format!(
                "Invalid BGRA buffer size {} for {}x{}",
                self.bgra.len(),
                self.width,
                self.height
            ));
        }
        let mut rgba = self.bgra.clone();
        for px in rgba.as_chunks_mut::<4>().0 {
            px.swap(0, 2); // B <-> R
            px[3] = 255;
        }
        RgbaImage::from_raw(self.width, self.height, rgba)
            .ok_or_else(|| "Failed to construct RGBA image".to_string())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SnapDiffResult {
    pub changed: bool,
    pub pct: f32,
    pub full_rect: [i32; 4],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dirty_rect: Option<[i32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<[u32; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_b64: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TemplateMatch {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub rect: [i32; 4],
    pub score: f32,
}

const GRID_W: usize = 160;
const GRID_H: usize = 90;
const MAX_DIFF_KEYS: usize = 32;

static DIFF_CACHE: OnceLock<Mutex<HashMap<String, Vec<u8>>>> = OnceLock::new();

fn diff_cache() -> &'static Mutex<HashMap<String, Vec<u8>>> {
    DIFF_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(windows)]
mod win {
    use super::BgraFrame;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
        GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT,
        DIB_RGB_COLORS, SRCCOPY,
    };
    use windows_sys::Win32::UI::HiDpi::{
        SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT,
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };

    struct ThreadDpiGuard(DPI_AWARENESS_CONTEXT);
    impl ThreadDpiGuard {
        fn enter() -> Self {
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

    pub fn capture_rect(x: i32, y: i32, w: i32, h: i32) -> Result<BgraFrame, String> {
        if w <= 0 || h <= 0 {
            return Err(format!("Invalid capture size: {}x{}", w, h));
        }
        let _dpi = ThreadDpiGuard::enter();
        unsafe {
            let screen_dc = GetDC(ptr::null_mut());
            if screen_dc.is_null() {
                return Err("GetDC failed".to_string());
            }
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_null() {
                ReleaseDC(ptr::null_mut(), screen_dc);
                return Err("CreateCompatibleDC failed".to_string());
            }
            let hbm = CreateCompatibleBitmap(screen_dc, w, h);
            if hbm.is_null() {
                DeleteDC(mem_dc);
                ReleaseDC(ptr::null_mut(), screen_dc);
                return Err("CreateCompatibleBitmap failed".to_string());
            }
            let old = SelectObject(mem_dc, hbm);
            let blt_ok = BitBlt(mem_dc, 0, 0, w, h, screen_dc, x, y, SRCCOPY | CAPTUREBLT);
            if blt_ok == 0 {
                SelectObject(mem_dc, old);
                DeleteObject(hbm);
                DeleteDC(mem_dc);
                ReleaseDC(ptr::null_mut(), screen_dc);
                return Err(
                    "BitBlt failed (desktop may be locked or on secure UAC screen)".to_string(),
                );
            }

            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h; // top-down DIB
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;

            let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
            let lines = GetDIBits(
                mem_dc,
                hbm,
                0,
                h as u32,
                bgra.as_mut_ptr() as *mut c_void,
                &mut bi,
                DIB_RGB_COLORS,
            );

            SelectObject(mem_dc, old);
            DeleteObject(hbm);
            DeleteDC(mem_dc);
            ReleaseDC(ptr::null_mut(), screen_dc);

            if lines == 0 {
                return Err("GetDIBits failed".to_string());
            }

            Ok(BgraFrame {
                x,
                y,
                width: w as u32,
                height: h as u32,
                bgra,
            })
        }
    }
}

#[cfg(windows)]
pub use win::capture_rect;

#[cfg(not(windows))]
pub fn capture_rect(_x: i32, _y: i32, _w: i32, _h: i32) -> Result<BgraFrame, String> {
    Err("Screen region capture is currently supported only on Windows".to_string())
}

/// Fast coarse-to-fine grayscale template matching over an in-memory grayscale template buffer.
pub fn find_luma_template_in_frame(
    frame: &BgraFrame,
    tgray: &[u8],
    tw: usize,
    th: usize,
    threshold: f32,
) -> Result<Option<TemplateMatch>, String> {
    let fw = frame.width as usize;
    let fh = frame.height as usize;
    if tw == 0 || th == 0 || tw > fw || th > fh || tgray.len() != tw * th {
        return Err(format!(
            "Invalid template size {}x{} for frame {}x{}",
            tw, th, fw, fh
        ));
    }

    let mut fgray = vec![0u8; fw * fh];
    for (i, out) in fgray.iter_mut().enumerate() {
        let idx = i * 4;
        let b = frame.bgra[idx] as u32;
        let g = frame.bgra[idx + 1] as u32;
        let r = frame.bgra[idx + 2] as u32;
        *out = ((r * 77 + g * 150 + b * 29) >> 8) as u8;
    }

    let eval_sad = |ox: usize, oy: usize, stride: usize| -> f32 {
        let mut sad = 0u64;
        let mut count = 0u64;
        let mut ty = 0;
        while ty < th {
            let frow = (oy + ty) * fw + ox;
            let trow = ty * tw;
            let mut tx = 0;
            while tx < tw {
                sad += fgray[frow + tx].abs_diff(tgray[trow + tx]) as u64;
                count += 1;
                tx += stride;
            }
            ty += stride;
        }
        1.0 - (sad as f32) / (count.max(1) as f32 * 255.0)
    };

    let coarse_stride = if tw * th > 2500 { 4 } else { 2 };
    let scan_step = if tw * th > 2500 { 2 } else { 1 };
    let max_x = fw - tw;
    let max_y = fh - th;

    let mut best_score = -1.0f32;
    let mut best_x = 0usize;
    let mut best_y = 0usize;

    let mut oy = 0;
    while oy <= max_y {
        let mut ox = 0;
        while ox <= max_x {
            let sc = eval_sad(ox, oy, coarse_stride);
            if sc > best_score {
                best_score = sc;
                best_x = ox;
                best_y = oy;
            }
            ox += scan_step;
        }
        oy += scan_step;
    }

    let rx0 = best_x.saturating_sub(scan_step);
    let ry0 = best_y.saturating_sub(scan_step);
    let rx1 = (best_x + scan_step).min(max_x);
    let ry1 = (best_y + scan_step).min(max_y);
    best_score = -1.0;
    for oy in ry0..=ry1 {
        for ox in rx0..=rx1 {
            let sc = eval_sad(ox, oy, 1);
            if sc > best_score {
                best_score = sc;
                best_x = ox;
                best_y = oy;
            }
        }
    }

    let rounded = (best_score * 1000.0).round() / 1000.0;
    if best_score < threshold {
        return Ok(None);
    }
    let sx = frame.x + best_x as i32;
    let sy = frame.y + best_y as i32;
    Ok(Some(TemplateMatch {
        x: sx + (tw as i32) / 2,
        y: sy + (th as i32) / 2,
        w: tw as i32,
        h: th as i32,
        rect: [sx, sy, tw as i32, th as i32],
        score: rounded,
    }))
}

/// Loads a PNG/JPEG template from disk or base64 data and runs grayscale template matching.
pub fn find_template_in_frame(
    frame: &BgraFrame,
    template_path: Option<&str>,
    template_b64: Option<&str>,
    threshold: f32,
) -> Result<Option<TemplateMatch>, String> {
    let tpl_img = if let Some(b64) = template_b64.map(str::trim).filter(|s| !s.is_empty()) {
        let cleaned = b64
            .split_once("base64,")
            .map(|(_, rest)| rest)
            .unwrap_or(b64);
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(cleaned)
            .map_err(|e| format!("Invalid template_b64: {}", e))?;
        image::load_from_memory(&bytes)
            .map_err(|e| format!("Decode template_b64 failed: {}", e))?
            .to_luma8()
    } else if let Some(path) = template_path.map(str::trim).filter(|s| !s.is_empty()) {
        image::open(path)
            .map_err(|e| format!("Open template '{}' failed: {}", path, e))?
            .to_luma8()
    } else {
        return Err("Expected 'template' file path or 'template_b64'".to_string());
    };

    find_luma_template_in_frame(
        frame,
        tpl_img.as_raw(),
        tpl_img.width() as usize,
        tpl_img.height() as usize,
        threshold,
    )
}

fn downsample_gray(frame: &BgraFrame) -> Vec<u8> {
    let mut out = vec![0u8; GRID_W * GRID_H];
    let fw = (frame.width as usize).max(1);
    let fh = (frame.height as usize).max(1);
    for gy in 0..GRID_H {
        let sy = (gy * fh / GRID_H).min(fh - 1);
        for gx in 0..GRID_W {
            let sx = (gx * fw / GRID_W).min(fw - 1);
            let idx = (sy * fw + sx) * 4;
            if idx + 2 < frame.bgra.len() {
                let b = frame.bgra[idx] as u32;
                let g = frame.bgra[idx + 1] as u32;
                let r = frame.bgra[idx + 2] as u32;
                out[gy * GRID_W + gx] = ((r * 77 + g * 150 + b * 29) >> 8) as u8;
            }
        }
    }
    out
}

/// Records a frame baseline for `key` without encoding JPEG output.
pub fn record_diff_baseline(frame: &BgraFrame, key: &str) {
    let cur = downsample_gray(frame);
    let mut cache = diff_cache().lock();
    if cache.len() >= MAX_DIFF_KEYS && !cache.contains_key(key) {
        cache.clear();
    }
    cache.insert(key.to_string(), cur);
}

/// Compares `frame` against the previous in-memory baseline for `key` and encodes
/// either the dirty crop or full frame as base64 JPEG when changed.
pub fn snap_diff(
    frame: &BgraFrame,
    threshold_pct: f32,
    max_width: u32,
    quality: u8,
    save_full: bool,
    return_b64: bool,
    key: &str,
) -> Result<SnapDiffResult, String> {
    let cur = downsample_gray(frame);
    let prev = {
        let mut cache = diff_cache().lock();
        if cache.len() >= MAX_DIFF_KEYS && !cache.contains_key(key) {
            cache.clear();
        }
        cache.insert(key.to_string(), cur.clone())
    };

    let full_rect = [frame.x, frame.y, frame.width as i32, frame.height as i32];

    let (changed, pct, dirty_rect) = if let Some(prev_bytes) = prev {
        let mut diff_count = 0usize;
        let mut min_x = GRID_W;
        let mut min_y = GRID_H;
        let mut max_x = 0usize;
        let mut max_y = 0usize;
        for gy in 0..GRID_H {
            for gx in 0..GRID_W {
                let i = gy * GRID_W + gx;
                if cur[i].abs_diff(prev_bytes[i]) > 12 {
                    diff_count += 1;
                    min_x = min_x.min(gx);
                    min_y = min_y.min(gy);
                    max_x = max_x.max(gx);
                    max_y = max_y.max(gy);
                }
            }
        }
        let pct = (diff_count as f32 * 100.0) / ((GRID_W * GRID_H) as f32);
        if pct < threshold_pct || diff_count == 0 {
            (false, (pct * 100.0).round() / 100.0, None)
        } else {
            let pad_x = (frame.width as i32 / GRID_W as i32).max(16);
            let pad_y = (frame.height as i32 / GRID_H as i32).max(16);
            let dx = ((min_x as i32 * frame.width as i32) / GRID_W as i32 - pad_x).max(0);
            let dy = ((min_y as i32 * frame.height as i32) / GRID_H as i32 - pad_y).max(0);
            let dx2 = (((max_x + 1) as i32 * frame.width as i32) / GRID_W as i32 + pad_x)
                .min(frame.width as i32);
            let dy2 = (((max_y + 1) as i32 * frame.height as i32) / GRID_H as i32 + pad_y)
                .min(frame.height as i32);
            (
                true,
                (pct * 100.0).round() / 100.0,
                Some([
                    frame.x + dx,
                    frame.y + dy,
                    (dx2 - dx).max(1),
                    (dy2 - dy).max(1),
                ]),
            )
        }
    } else {
        (true, 100.0, Some(full_rect))
    };

    if !changed {
        return Ok(SnapDiffResult {
            changed: false,
            pct,
            full_rect,
            dirty_rect: None,
            size: None,
            image_b64: None,
        });
    }

    if !return_b64 {
        return Ok(SnapDiffResult {
            changed: true,
            pct,
            full_rect,
            dirty_rect,
            size: Some([frame.width, frame.height]),
            image_b64: None,
        });
    }

    let rgba = frame.to_rgba_image()?;
    let mut img = DynamicImage::ImageRgba8(rgba);

    if !save_full {
        if let Some(dr) = dirty_rect {
            let cx = (dr[0] - frame.x).max(0) as u32;
            let cy = (dr[1] - frame.y).max(0) as u32;
            let cw = (dr[2].max(1) as u32).min(frame.width.saturating_sub(cx));
            let ch = (dr[3].max(1) as u32).min(frame.height.saturating_sub(cy));
            if cw > 0 && ch > 0 {
                img = img.crop_imm(cx, cy, cw, ch);
            }
        }
    }

    let max_w = max_width.clamp(160, 2560);
    if img.width() > max_w {
        let new_h = ((img.height() as f64) * (max_w as f64 / img.width() as f64))
            .round()
            .max(1.0) as u32;
        img = img.resize_exact(max_w, new_h, FilterType::Triangle);
    }

    let rgb = img.to_rgb8();
    let mut jpeg = Vec::with_capacity(32 * 1024);
    let mut enc = JpegEncoder::new_with_quality(&mut jpeg, quality.clamp(30, 95));
    enc.encode_image(&rgb)
        .map_err(|e| format!("JPEG encode failed: {}", e))?;

    Ok(SnapDiffResult {
        changed: true,
        pct,
        full_rect,
        dirty_rect,
        size: Some([rgb.width(), rgb.height()]),
        image_b64: Some(base64::engine::general_purpose::STANDARD.encode(&jpeg)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_frame(w: u32, h: u32, r: u8, g: u8, b: u8) -> BgraFrame {
        let mut bgra = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            bgra.extend_from_slice(&[b, g, r, 255]);
        }
        BgraFrame {
            x: 100,
            y: 200,
            width: w,
            height: h,
            bgra,
        }
    }

    #[test]
    fn template_matching_finds_exact_patch() {
        let mut frame = solid_frame(64, 64, 20, 20, 20);
        // Paint a bright 8x8 square at local (20, 30)
        for y in 30..38 {
            for x in 20..28 {
                let idx = (y * 64 + x) * 4;
                frame.bgra[idx] = 240;
                frame.bgra[idx + 1] = 240;
                frame.bgra[idx + 2] = 240;
            }
        }
        let tpl = vec![240u8; 8 * 8];
        let hit = find_luma_template_in_frame(&frame, &tpl, 8, 8, 0.95)
            .unwrap()
            .expect("should match bright square");
        assert_eq!(hit.rect, [120, 230, 8, 8]);
        assert_eq!((hit.x, hit.y), (124, 234));
        assert!(hit.score >= 0.99);
    }

    #[test]
    fn snap_diff_detects_no_change_and_change() {
        let key = format!("test_diff_{}", std::process::id());
        let f1 = solid_frame(160, 90, 10, 10, 10);
        let r1 = snap_diff(&f1, 0.5, 320, 70, false, false, &key).unwrap();
        assert!(r1.changed);

        let r2 = snap_diff(&f1, 0.5, 320, 70, false, false, &key).unwrap();
        assert!(!r2.changed);
        assert_eq!(r2.pct, 0.0);

        let mut f2 = f1.clone();
        for y in 10..40 {
            for x in 10..50 {
                let idx = (y * 160 + x) * 4;
                f2.bgra[idx] = 250;
                f2.bgra[idx + 1] = 250;
                f2.bgra[idx + 2] = 250;
            }
        }
        let r3 = snap_diff(&f2, 0.5, 320, 70, false, true, &key).unwrap();
        assert!(r3.changed);
        assert!(r3.dirty_rect.is_some());
        assert!(r3.image_b64.is_some());
    }
}
