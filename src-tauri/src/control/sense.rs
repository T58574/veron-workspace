//! Semantic screen translator (`/api/control/sense`): combines Windows UI
//! Automation with automatic WinRT OCR fallback, numbered Set-of-Mark (`[1..N]`)
//! JPEG overlays, per-window delta diffing, and `/api/control/click-mark`.

use crate::control::input::{list_windows, mouse_click_with_mods, MouseButton};
use crate::control::ocr::recognize_frame;
use crate::control::uia::dump_ui_tree;
use crate::control::vision::{capture_rect, BgraFrame};
use crate::control::window_ops::{get_window_rect, get_window_title, resolve_hwnd};
use base64::Engine;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, RgbaImage};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SenseElement {
    pub mark: usize,
    pub source: String, // "uia" | "ocr"
    pub role: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aid: Option<String>,
    pub rect: [i32; 4],   // screen coords [x, y, w, h]
    pub center: [i32; 2], // screen coords [cx, cy]
}

#[derive(Debug, Clone, Serialize)]
pub struct BriefWindow {
    pub hwnd: i64,
    pub title: String,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SenseDelta {
    pub had_prev: bool,
    pub added: Vec<SenseElement>,
    pub removed: Vec<String>,
    pub total_now: usize,
    pub total_prev: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct SenseOutput {
    pub hwnd: i64,
    pub title: String,
    pub rect: [i32; 4],
    pub uia_count: usize,
    pub ocr_count: usize,
    pub elements: Vec<SenseElement>,
    pub digest: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub windows: Option<Vec<BriefWindow>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta: Option<SenseDelta>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub som_size: Option<[u32; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub som_b64: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SenseRequest {
    pub window: Option<String>,
    pub hwnd: Option<i64>,
    pub filter: Option<String>,
    pub include_text: bool,
    pub limit: usize,
    pub ocr_fallback: String, // "auto" | "always" | "never"
    pub lang: Option<String>,
    pub som: bool,
    pub som_max_w: u32,
    pub som_quality: u8,
    pub diff: bool,
    pub include_windows: bool,
}

impl Default for SenseRequest {
    fn default() -> Self {
        Self {
            window: None,
            hwnd: None,
            filter: None,
            include_text: false,
            limit: 80,
            ocr_fallback: "auto".to_string(),
            lang: None,
            som: false,
            som_max_w: 1280,
            som_quality: 72,
            diff: false,
            include_windows: true,
        }
    }
}

#[derive(Debug, Clone)]
struct CachedSense {
    hwnd: i64,
    elements: Vec<SenseElement>,
}

static LAST_SENSE: OnceLock<Mutex<Option<CachedSense>>> = OnceLock::new();
static SENSE_BY_HWND: OnceLock<Mutex<HashMap<i64, Vec<SenseElement>>>> = OnceLock::new();

fn last_sense() -> &'static Mutex<Option<CachedSense>> {
    LAST_SENSE.get_or_init(|| Mutex::new(None))
}

fn sense_by_hwnd() -> &'static Mutex<HashMap<i64, Vec<SenseElement>>> {
    SENSE_BY_HWND.get_or_init(|| Mutex::new(HashMap::new()))
}

fn elem_signature(e: &SenseElement) -> String {
    match &e.aid {
        Some(a) if !a.is_empty() => format!("{}|{}|{}", e.role, e.name, a),
        _ => format!("{}|{}", e.role, e.name),
    }
}

fn rect_contains_point(r: [i32; 4], x: i32, y: i32) -> bool {
    x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3]
}

fn near_same_rect(a: [i32; 4], b: [i32; 4]) -> bool {
    (a[0] - b[0]).abs() <= 4
        && (a[1] - b[1]).abs() <= 4
        && (a[2] - b[2]).abs() <= 6
        && (a[3] - b[3]).abs() <= 6
}

fn compute_delta(prev_opt: Option<&[SenseElement]>, elements: &[SenseElement]) -> SenseDelta {
    match prev_opt {
        Some(prev) => {
            let prev_sigs: HashSet<String> = prev.iter().map(elem_signature).collect();
            let now_sigs: HashSet<String> = elements.iter().map(elem_signature).collect();
            let added: Vec<SenseElement> = elements
                .iter()
                .filter(|e| !prev_sigs.contains(&elem_signature(e)))
                .cloned()
                .collect();
            let removed: Vec<String> = prev
                .iter()
                .filter(|e| !now_sigs.contains(&elem_signature(e)))
                .map(|e| format!("{} \"{}\"", e.role, e.name))
                .collect();
            SenseDelta {
                had_prev: true,
                added,
                removed,
                total_now: elements.len(),
                total_prev: prev.len(),
            }
        }
        None => SenseDelta {
            had_prev: false,
            added: elements.to_vec(),
            removed: Vec::new(),
            total_now: elements.len(),
            total_prev: 0,
        },
    }
}

fn glyph_3x5(ch: char) -> [u8; 5] {
    match ch {
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b010, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        _ => [0; 5],
    }
}

pub fn draw_som_overlay(
    img: &mut RgbaImage,
    origin_x: i32,
    origin_y: i32,
    src_w: u32,
    src_h: u32,
    elements: &[SenseElement],
) {
    let dst_w = img.width() as i32;
    let dst_h = img.height() as i32;
    if src_w == 0 || src_h == 0 || dst_w <= 0 || dst_h <= 0 {
        return;
    }
    let sx = dst_w as f64 / src_w as f64;
    let sy = dst_h as f64 / src_h as f64;

    for el in elements {
        let [rx, ry, rw, rh] = el.rect;
        let x1 = (((rx - origin_x) as f64) * sx).round() as i32;
        let y1 = (((ry - origin_y) as f64) * sy).round() as i32;
        let x2 = (((rx + rw - origin_x) as f64) * sx).round() as i32;
        let y2 = (((ry + rh - origin_y) as f64) * sy).round() as i32;

        // Distinct accent: warm terracotta for UIA, ocean blue for OCR
        let border: [u8; 3] = if el.source == "ocr" {
            [103, 153, 226]
        } else {
            [217, 119, 87]
        };

        for x in x1.max(0)..=x2.min(dst_w - 1) {
            if y1 >= 0 && y1 < dst_h {
                let p = img.get_pixel_mut(x as u32, y1 as u32);
                p[0] = border[0];
                p[1] = border[1];
                p[2] = border[2];
            }
            if y2 >= 0 && y2 < dst_h {
                let p = img.get_pixel_mut(x as u32, y2 as u32);
                p[0] = border[0];
                p[1] = border[1];
                p[2] = border[2];
            }
        }
        for y in y1.max(0)..=y2.min(dst_h - 1) {
            if x1 >= 0 && x1 < dst_w {
                let p = img.get_pixel_mut(x1 as u32, y as u32);
                p[0] = border[0];
                p[1] = border[1];
                p[2] = border[2];
            }
            if x2 >= 0 && x2 < dst_w {
                let p = img.get_pixel_mut(x2 as u32, y as u32);
                p[0] = border[0];
                p[1] = border[1];
                p[2] = border[2];
            }
        }

        let label = el.mark.to_string();
        let scale = 2i32;
        let pad = 2i32;
        let bw = (label.len() as i32) * 4 * scale - scale + pad * 2;
        let bh = 5 * scale + pad * 2;
        let bx = x1.clamp(0, (dst_w - bw).max(0));
        let by = (y1 - bh + 2).clamp(0, (dst_h - bh).max(0));

        for dy in 0..bh {
            for dx in 0..bw {
                let px = bx + dx;
                let py = by + dy;
                if px >= 0 && px < dst_w && py >= 0 && py < dst_h {
                    let is_edge = dx == 0 || dy == 0 || dx == bw - 1 || dy == bh - 1;
                    let p = img.get_pixel_mut(px as u32, py as u32);
                    if is_edge {
                        p[0] = border[0];
                        p[1] = border[1];
                        p[2] = border[2];
                    } else {
                        p[0] = 20;
                        p[1] = 20;
                        p[2] = 19;
                    }
                }
            }
        }
        for (ci, ch) in label.chars().enumerate() {
            let g = glyph_3x5(ch);
            for (ry_g, row) in g.iter().enumerate() {
                for rx_g in 0..3 {
                    if ((row >> (2 - rx_g)) & 1) == 1 {
                        for sy_g in 0..scale {
                            for sx_g in 0..scale {
                                let px = bx + pad + (ci as i32 * 4 + rx_g) * scale + sx_g;
                                let py = by + pad + (ry_g as i32) * scale + sy_g;
                                if px >= 0 && px < dst_w && py >= 0 && py < dst_h {
                                    let p = img.get_pixel_mut(px as u32, py as u32);
                                    p[0] = 250;
                                    p[1] = 249;
                                    p[2] = 245;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn build_sense(req: &SenseRequest) -> Result<SenseOutput, String> {
    let hwnd = resolve_hwnd(req.window.as_deref(), req.hwnd)?;
    let title = get_window_title(hwnd);
    let win_rect = get_window_rect(hwnd);
    if win_rect[2] <= 1 || win_rect[3] <= 1 {
        return Err(format!("Window rect invalid: {:?}", win_rect));
    }

    let limit = req.limit.clamp(5, 250);
    let mut elements: Vec<SenseElement> = Vec::new();
    let mut uia_count = 0usize;
    let mut ocr_count = 0usize;

    // 1. UI Automation pass
    if let Ok(snap) = dump_ui_tree(hwnd, req.include_text, req.filter.as_deref(), limit * 2) {
        for it in snap.items {
            if elements.len() >= limit {
                break;
            }
            let [x, y, w, h] = it.rect;
            if x + w < win_rect[0]
                || y + h < win_rect[1]
                || x > win_rect[0] + win_rect[2]
                || y > win_rect[1] + win_rect[3]
            {
                continue;
            }
            let is_input = matches!(it.role.as_str(), "edit" | "combo" | "check" | "radio");
            if it.name.trim().is_empty() && it.aid.is_none() && !is_input {
                continue;
            }
            if elements
                .iter()
                .any(|e| e.role == it.role && e.name == it.name && near_same_rect(e.rect, it.rect))
            {
                continue;
            }
            let cx = x + w / 2;
            let cy = y + h / 2;
            elements.push(SenseElement {
                mark: elements.len() + 1,
                source: "uia".to_string(),
                role: it.role,
                name: it.name,
                aid: it.aid,
                rect: it.rect,
                center: [cx, cy],
            });
            uia_count += 1;
        }
    }

    // 2. Smart WinRT OCR fallback (auto when UIA finds < 6 items, or always)
    let want_ocr = match req.ocr_fallback.as_str() {
        "always" | "on" | "true" => true,
        "never" | "off" | "false" => false,
        _ => uia_count < 6,
    };

    let mut cached_frame: Option<BgraFrame> = None;
    if want_ocr && elements.len() < limit {
        if let Ok(frame) = capture_rect(win_rect[0], win_rect[1], win_rect[2], win_rect[3]) {
            if let Ok(ocr_out) = recognize_frame(&frame, req.lang.as_deref(), true) {
                let needle = req.filter.as_ref().map(|s| s.to_lowercase());
                if let Some(lines) = ocr_out.lines {
                    for line in lines {
                        if elements.len() >= limit {
                            break;
                        }
                        let txt = line.text.trim().to_string();
                        if txt.is_empty() || line.rect[2] <= 1 || line.rect[3] <= 1 {
                            continue;
                        }
                        if let Some(ref nd) = needle {
                            if !txt.to_lowercase().contains(nd) {
                                continue;
                            }
                        }
                        let cx = line.rect[0] + line.rect[2] / 2;
                        let cy = line.rect[1] + line.rect[3] / 2;
                        if elements.iter().any(|e| {
                            e.source == "uia"
                                && !e.name.is_empty()
                                && rect_contains_point(e.rect, cx, cy)
                        }) {
                            continue;
                        }
                        let short_name = if txt.chars().count() > 80 {
                            let mut s: String = txt.chars().take(77).collect();
                            s.push_str("...");
                            s
                        } else {
                            txt
                        };
                        elements.push(SenseElement {
                            mark: elements.len() + 1,
                            source: "ocr".to_string(),
                            role: "ocr".to_string(),
                            name: short_name,
                            aid: None,
                            rect: line.rect,
                            center: [cx, cy],
                        });
                        ocr_count += 1;
                    }
                }
            }
            cached_frame = Some(frame);
        }
    }

    // 3. Delta against previous snapshot of this hwnd
    let delta = if req.diff {
        let prev = sense_by_hwnd().lock().get(&hwnd).cloned();
        Some(compute_delta(prev.as_deref(), &elements))
    } else {
        None
    };

    *last_sense().lock() = Some(CachedSense {
        hwnd,
        elements: elements.clone(),
    });
    {
        let mut map = sense_by_hwnd().lock();
        if map.len() > 32 && !map.contains_key(&hwnd) {
            map.clear();
        }
        map.insert(hwnd, elements.clone());
    }

    // 4. Compact LLM-friendly digest
    let mut digest = format!(
        "WIN \"{}\" hwnd={} rect={:?} (uia={}, ocr={})\n",
        title, hwnd, win_rect, uia_count, ocr_count
    );
    for el in &elements {
        if let Some(ref aid) = el.aid {
            digest.push_str(&format!(
                "[{}] {} \"{}\" aid={} ({},{})\n",
                el.mark, el.role, el.name, aid, el.center[0], el.center[1]
            ));
        } else {
            digest.push_str(&format!(
                "[{}] {} \"{}\" ({},{})\n",
                el.mark, el.role, el.name, el.center[0], el.center[1]
            ));
        }
    }

    // 5. Optional Set-of-Mark JPEG
    let mut som_size = None;
    let mut som_b64 = None;
    if req.som {
        let frame = match cached_frame {
            Some(f) => f,
            None => capture_rect(win_rect[0], win_rect[1], win_rect[2], win_rect[3])?,
        };
        let mut rgba = frame.to_rgba_image()?;
        let max_w = req.som_max_w.clamp(320, 2560);
        if rgba.width() > max_w {
            let new_h = ((rgba.height() as f64) * (max_w as f64 / rgba.width() as f64))
                .round()
                .max(1.0) as u32;
            rgba = DynamicImage::ImageRgba8(rgba)
                .resize_exact(max_w, new_h, FilterType::Triangle)
                .to_rgba8();
        }
        draw_som_overlay(
            &mut rgba,
            frame.x,
            frame.y,
            frame.width,
            frame.height,
            &elements,
        );
        som_size = Some([rgba.width(), rgba.height()]);
        let rgb = DynamicImage::ImageRgba8(rgba).to_rgb8();
        let mut jpeg_buf = Vec::new();
        let mut enc = JpegEncoder::new_with_quality(&mut jpeg_buf, req.som_quality.clamp(35, 95));
        enc.encode_image(&rgb)
            .map_err(|e| format!("SoM JPEG encode failed: {}", e))?;
        som_b64 = Some(base64::engine::general_purpose::STANDARD.encode(&jpeg_buf));
    }

    let windows = if req.include_windows {
        list_windows().ok().map(|wins| {
            wins.into_iter()
                .take(16)
                .map(|w| BriefWindow {
                    hwnd: w.hwnd,
                    title: w.title,
                    active: w.is_foreground,
                })
                .collect()
        })
    } else {
        None
    };

    Ok(SenseOutput {
        hwnd,
        title,
        rect: win_rect,
        uia_count,
        ocr_count,
        elements,
        digest,
        windows,
        delta,
        som_size,
        som_b64,
    })
}

pub fn click_mark(
    mark: usize,
    button: &str,
    double: bool,
    mods: &[String],
) -> Result<SenseElement, String> {
    let el = {
        let guard = last_sense().lock();
        let cached = guard.as_ref().ok_or_else(|| {
            "No cached /sense snapshot; call /api/control/sense first".to_string()
        })?;
        cached
            .elements
            .iter()
            .find(|e| e.mark == mark)
            .cloned()
            .ok_or_else(|| {
                format!(
                    "Mark {} not found in cached /sense (hwnd={}, count={})",
                    mark,
                    cached.hwnd,
                    cached.elements.len()
                )
            })?
    };

    let btn = MouseButton::parse(button)?;
    mouse_click_with_mods(el.center[0], el.center[1], btn, double, mods)?;
    Ok(el)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn elem(mark: usize, role: &str, name: &str, rect: [i32; 4]) -> SenseElement {
        SenseElement {
            mark,
            source: "uia".to_string(),
            role: role.to_string(),
            name: name.to_string(),
            aid: None,
            rect,
            center: [rect[0] + rect[2] / 2, rect[1] + rect[3] / 2],
        }
    }

    #[test]
    fn computes_sense_delta_added_and_removed() {
        let prev = vec![
            elem(1, "btn", "OK", [0, 0, 50, 20]),
            elem(2, "btn", "Cancel", [60, 0, 50, 20]),
        ];
        let now = vec![
            elem(1, "btn", "OK", [0, 0, 50, 20]),
            elem(2, "btn", "Apply", [120, 0, 50, 20]),
        ];
        let delta = compute_delta(Some(&prev), &now);
        assert!(delta.had_prev);
        assert_eq!(delta.added.len(), 1);
        assert_eq!(delta.added[0].name, "Apply");
        assert_eq!(delta.removed, vec!["btn \"Cancel\""]);
    }

    #[test]
    fn draws_som_badges_without_panicking() {
        let mut img = RgbaImage::new(200, 100);
        let els = vec![
            elem(1, "btn", "Save", [10, 10, 60, 24]),
            SenseElement {
                source: "ocr".to_string(),
                ..elem(12, "ocr", "Export", [150, 70, 48, 20])
            },
        ];
        draw_som_overlay(&mut img, 0, 0, 200, 100, &els);
        // Border pixel of mark 1 should be terracotta (217, 119, 87)
        let p = img.get_pixel(10, 10);
        assert_eq!([p[0], p[1], p[2]], [217, 119, 87]);
    }
}
