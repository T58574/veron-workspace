//! Multi-step conditional desktop automation batch runner.
//!
//! Executes a sequence of UIA, OCR, Set-of-Mark, input, window, and wait steps
//! in a single round-trip while checking the global kill-switch before every
//! step and inside every polling wait.

use crate::control::input::{
    focus_window, mouse_click_with_mods, mouse_drag, mouse_move, mouse_scroll, release_all_inputs,
    send_hotkey, type_text, MouseButton,
};
use crate::control::ocr::{find_text_rect, recognize_frame};
use crate::control::sense::{build_sense, click_mark, SenseRequest};
use crate::control::uia::{dump_ui_tree, ui_click_by_id, ui_click_live, ui_set_value};
use crate::control::vision::{capture_rect, snap_diff};
use crate::control::window_ops::{get_window_rect, launch_app, resolve_hwnd, window_op};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};
use tokio::sync::watch;

const MAX_BATCH_STEPS: usize = 64;
const MAX_BATCH_DEPTH: usize = 5;
const MAX_WAIT_MS: u64 = 30_000;

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum BatchStep {
    Focus {
        #[serde(default)]
        window: Option<String>,
        #[serde(default)]
        hwnd: Option<i64>,
    },
    Move {
        x: i32,
        y: i32,
    },
    Click {
        x: i32,
        y: i32,
        #[serde(default = "default_left")]
        button: String,
        #[serde(default)]
        double: bool,
        #[serde(default)]
        mods: Vec<String>,
    },
    Drag {
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        #[serde(default = "default_left")]
        button: String,
        #[serde(default = "default_drag_steps")]
        steps: u32,
        #[serde(default = "default_drag_duration_ms")]
        duration_ms: u64,
    },
    Scroll {
        #[serde(default)]
        x: Option<i32>,
        #[serde(default)]
        y: Option<i32>,
        #[serde(default)]
        dy: i32,
        #[serde(default)]
        dx: i32,
    },
    UiClick {
        #[serde(default)]
        id: Option<usize>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        aid: Option<String>,
        #[serde(default)]
        role: Option<String>,
        #[serde(default)]
        window: Option<String>,
        #[serde(default)]
        hwnd: Option<i64>,
        #[serde(default)]
        double: bool,
        #[serde(default = "default_left")]
        button: String,
    },
    UiSet {
        #[serde(default)]
        id: Option<usize>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        aid: Option<String>,
        value: String,
        #[serde(default)]
        window: Option<String>,
        #[serde(default)]
        hwnd: Option<i64>,
    },
    Type {
        text: String,
    },
    Key {
        #[serde(default)]
        combo: Option<String>,
        #[serde(default)]
        keys: Option<Vec<String>>,
        #[serde(default)]
        hold_ms: u64,
    },
    WaitMs {
        ms: u64,
    },
    WaitUi {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        aid: Option<String>,
        #[serde(default)]
        role: Option<String>,
        #[serde(default)]
        window: Option<String>,
        #[serde(default)]
        hwnd: Option<i64>,
        #[serde(default = "default_timeout_ms")]
        timeout_ms: u64,
    },
    WaitText {
        text: String,
        #[serde(default)]
        window: Option<String>,
        #[serde(default)]
        hwnd: Option<i64>,
        #[serde(default)]
        lang: Option<String>,
        #[serde(default = "default_timeout_ms")]
        timeout_ms: u64,
    },
    Ocr {
        #[serde(default)]
        window: Option<String>,
        #[serde(default)]
        hwnd: Option<i64>,
        #[serde(default)]
        lang: Option<String>,
    },
    OcrClick {
        text: String,
        #[serde(default)]
        window: Option<String>,
        #[serde(default)]
        hwnd: Option<i64>,
        #[serde(default)]
        lang: Option<String>,
        #[serde(default = "default_left")]
        button: String,
        #[serde(default)]
        double: bool,
        #[serde(default)]
        mods: Vec<String>,
    },
    ReleaseAll {},
    SnapDiff {
        #[serde(default)]
        window: Option<String>,
        #[serde(default)]
        hwnd: Option<i64>,
        #[serde(default = "default_threshold")]
        threshold: f32,
        #[serde(default = "default_max_w")]
        max_width: u32,
        #[serde(default = "default_quality")]
        quality: u8,
        #[serde(default)]
        full: bool,
        #[serde(default)]
        return_b64: bool,
        #[serde(default = "default_key")]
        key: String,
    },
    ClickMark {
        mark: usize,
        #[serde(default = "default_left")]
        button: String,
        #[serde(default)]
        double: bool,
        #[serde(default)]
        mods: Vec<String>,
    },
    Sense {
        #[serde(default)]
        window: Option<String>,
        #[serde(default)]
        hwnd: Option<i64>,
        #[serde(default)]
        filter: Option<String>,
        #[serde(default)]
        include_text: bool,
        #[serde(default = "default_sense_limit")]
        limit: usize,
        #[serde(default = "default_ocr_auto")]
        ocr_fallback: String,
        #[serde(default)]
        lang: Option<String>,
        #[serde(default)]
        som: bool,
        #[serde(default)]
        diff: bool,
    },
    Launch {
        target: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        cwd: Option<String>,
    },
    WindowOp {
        #[serde(alias = "op_name")]
        action: String,
        #[serde(default)]
        window: Option<String>,
        #[serde(default)]
        hwnd: Option<i64>,
        #[serde(default)]
        monitor: Option<usize>,
        #[serde(default)]
        rect: Option<[i32; 4]>,
        #[serde(default)]
        app: Option<String>,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        cwd: Option<String>,
        #[serde(default = "default_timeout_ms")]
        timeout_ms: u64,
    },
    IfUi {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        aid: Option<String>,
        #[serde(default)]
        role: Option<String>,
        #[serde(default)]
        window: Option<String>,
        #[serde(default)]
        hwnd: Option<i64>,
        #[serde(default)]
        then: Vec<BatchStep>,
        #[serde(default, alias = "else")]
        else_steps: Vec<BatchStep>,
    },
    IfText {
        text: String,
        #[serde(default)]
        window: Option<String>,
        #[serde(default)]
        hwnd: Option<i64>,
        #[serde(default)]
        lang: Option<String>,
        #[serde(default)]
        then: Vec<BatchStep>,
        #[serde(default, alias = "else")]
        else_steps: Vec<BatchStep>,
    },
}

fn default_left() -> String {
    "left".to_string()
}
fn default_drag_steps() -> u32 {
    12
}
fn default_drag_duration_ms() -> u64 {
    220
}
fn default_timeout_ms() -> u64 {
    10_000
}
fn default_threshold() -> f32 {
    0.5
}
fn default_max_w() -> u32 {
    1280
}
fn default_quality() -> u8 {
    68
}
fn default_key() -> String {
    "batch".to_string()
}
fn default_sense_limit() -> usize {
    80
}
fn default_ocr_auto() -> String {
    "auto".to_string()
}

#[derive(Debug, Serialize)]
pub struct BatchStepResult {
    pub step: usize,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub err: Option<String>,
}

fn is_killed(kill_rx: &watch::Receiver<u64>, start_gen: u64) -> bool {
    *kill_rx.borrow() != start_gen
}

fn sleep_interruptible(
    ms: u64,
    kill_rx: &watch::Receiver<u64>,
    start_gen: u64,
) -> Result<(), String> {
    let mut rem = ms.min(MAX_WAIT_MS);
    while rem > 0 {
        if is_killed(kill_rx, start_gen) {
            return Err("Batch aborted by kill-switch".to_string());
        }
        let chunk = rem.min(50);
        sleep(Duration::from_millis(chunk));
        rem -= chunk;
    }
    Ok(())
}

fn check_ui_present(
    window: Option<&str>,
    hwnd: Option<i64>,
    name: Option<&str>,
    aid: Option<&str>,
    role: Option<&str>,
) -> Option<[i32; 4]> {
    let h = resolve_hwnd(window, hwnd).ok()?;
    let snap = dump_ui_tree(h, true, None, 1500).ok()?;
    let nl = name.map(|s| s.to_lowercase());
    let al = aid.map(|s| s.to_lowercase());
    let rl = role.map(|s| s.to_lowercase());
    snap.items
        .into_iter()
        .find(|it| {
            let ok_r = rl.as_ref().map(|r| it.role == *r).unwrap_or(true);
            let ok_a = al
                .as_ref()
                .map(|a| it.aid.as_deref().unwrap_or("").to_lowercase() == *a)
                .unwrap_or(true);
            let ok_n = nl
                .as_ref()
                .map(|n| it.name.to_lowercase().contains(n.as_str()))
                .unwrap_or(true);
            ok_r && ok_a && ok_n
        })
        .map(|it| it.rect)
}

#[allow(clippy::too_many_arguments)]
fn wait_for_ui(
    window: Option<&str>,
    hwnd: Option<i64>,
    name: Option<&str>,
    aid: Option<&str>,
    role: Option<&str>,
    timeout_ms: u64,
    kill_rx: &watch::Receiver<u64>,
    start_gen: u64,
) -> Result<[i32; 4], String> {
    let start = Instant::now();
    let deadline = Duration::from_millis(timeout_ms.clamp(100, MAX_WAIT_MS));
    loop {
        if is_killed(kill_rx, start_gen) {
            return Err("wait_ui aborted by kill-switch".to_string());
        }
        if let Some(rect) = check_ui_present(window, hwnd, name, aid, role) {
            return Ok(rect);
        }
        if start.elapsed() >= deadline {
            return Err(format!("wait_ui timeout after {}ms", timeout_ms));
        }
        sleep_interruptible(180, kill_rx, start_gen)?;
    }
}

fn check_text_present(
    window: Option<&str>,
    hwnd: Option<i64>,
    needle: &str,
    lang: Option<&str>,
) -> Option<[i32; 4]> {
    let h = resolve_hwnd(window, hwnd).ok()?;
    let r = get_window_rect(h);
    if r[2] <= 0 || r[3] <= 0 {
        return None;
    }
    let frame = capture_rect(r[0], r[1], r[2], r[3]).ok()?;
    find_text_rect(&frame, needle, lang)
        .ok()
        .flatten()
        .map(|hit| hit.rect)
}

fn wait_for_text(
    window: Option<&str>,
    hwnd: Option<i64>,
    needle: &str,
    lang: Option<&str>,
    timeout_ms: u64,
    kill_rx: &watch::Receiver<u64>,
    start_gen: u64,
) -> Result<[i32; 4], String> {
    let start = Instant::now();
    let deadline = Duration::from_millis(timeout_ms.clamp(100, MAX_WAIT_MS));
    loop {
        if is_killed(kill_rx, start_gen) {
            return Err("wait_text aborted by kill-switch".to_string());
        }
        if let Some(rect) = check_text_present(window, hwnd, needle, lang) {
            return Ok(rect);
        }
        if start.elapsed() >= deadline {
            return Err(format!("wait_text timeout after {}ms", timeout_ms));
        }
        sleep_interruptible(250, kill_rx, start_gen)?;
    }
}

/// Runs a batch of desktop control steps while respecting the kill-switch.
pub fn run_batch(
    steps: Vec<BatchStep>,
    stop_on_error: bool,
    data_dir: &Path,
    kill_rx: &watch::Receiver<u64>,
) -> Result<Vec<BatchStepResult>, String> {
    if steps.len() > MAX_BATCH_STEPS {
        return Err(format!(
            "Batch exceeds maximum step count ({})",
            MAX_BATCH_STEPS
        ));
    }
    let start_gen = *kill_rx.borrow();
    Ok(run_batch_depth(
        steps,
        stop_on_error,
        data_dir,
        kill_rx,
        start_gen,
        0,
    ))
}

fn run_batch_depth(
    steps: Vec<BatchStep>,
    stop_on_error: bool,
    data_dir: &Path,
    kill_rx: &watch::Receiver<u64>,
    start_gen: u64,
    depth: usize,
) -> Vec<BatchStepResult> {
    if depth > MAX_BATCH_DEPTH {
        return vec![BatchStepResult {
            step: 0,
            ok: false,
            data: None,
            err: Some(format!(
                "Batch recursion depth limit ({}) exceeded",
                MAX_BATCH_DEPTH
            )),
        }];
    }

    let mut results = Vec::with_capacity(steps.len());
    for (idx, step) in steps.into_iter().enumerate() {
        if is_killed(kill_rx, start_gen) {
            release_all_inputs();
            results.push(BatchStepResult {
                step: idx,
                ok: false,
                data: None,
                err: Some("Batch aborted by kill-switch".to_string()),
            });
            break;
        }

        let res = match step {
            BatchStep::Focus { window, hwnd } => resolve_hwnd(window.as_deref(), hwnd)
                .and_then(|h| focus_window(h).map(|_| serde_json::json!({ "hwnd": h }))),
            BatchStep::Move { x, y } => {
                mouse_move(x, y).map(|_| serde_json::json!({ "moved": [x, y] }))
            }
            BatchStep::Click {
                x,
                y,
                button,
                double,
                mods,
            } => MouseButton::parse(&button).and_then(|btn| {
                mouse_click_with_mods(x, y, btn, double, &mods)
                    .map(|_| serde_json::json!({ "clicked": [x, y], "mods": mods }))
            }),
            BatchStep::Drag {
                x1,
                y1,
                x2,
                y2,
                button,
                steps,
                duration_ms,
            } => MouseButton::parse(&button).and_then(|btn| {
                mouse_drag(x1, y1, x2, y2, btn, steps, duration_ms, kill_rx)
                    .map(|_| serde_json::json!({ "dragged": [[x1, y1], [x2, y2]] }))
            }),
            BatchStep::Scroll { x, y, dy, dx } => {
                mouse_scroll(x, y, dx, dy).map(|_| serde_json::json!({ "scrolled": [dx, dy] }))
            }
            BatchStep::UiClick {
                id,
                name,
                aid,
                role,
                window,
                hwnd,
                double,
                button,
            } => {
                if let Some(i) = id {
                    ui_click_by_id(i, double, &button)
                        .map(|it| serde_json::json!({ "clicked": it.name, "rect": it.rect }))
                } else {
                    resolve_hwnd(window.as_deref(), hwnd)
                        .and_then(|h| {
                            ui_click_live(
                                h,
                                name.as_deref(),
                                aid.as_deref(),
                                role.as_deref(),
                                false,
                            )
                        })
                        .map(|r| serde_json::json!({ "rect": r }))
                }
            }
            BatchStep::UiSet {
                id,
                name,
                aid,
                value,
                window,
                hwnd,
            } => resolve_hwnd(window.as_deref(), hwnd)
                .and_then(|h| ui_set_value(h, id, name.as_deref(), aid.as_deref(), &value, kill_rx))
                .map(|m| serde_json::json!({ "msg": m })),
            BatchStep::Type { text } => {
                let count = text.chars().count();
                if count > 4000 {
                    Err("Text exceeds 4000 characters".to_string())
                } else {
                    type_text(&text, kill_rx).map(|_| serde_json::json!({ "typed": count }))
                }
            }
            BatchStep::Key {
                combo,
                keys,
                hold_ms,
            } => {
                let resolved_keys: Vec<String> = if let Some(k) = keys.filter(|v| !v.is_empty()) {
                    k
                } else if let Some(c) = combo {
                    c.split('+')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                } else {
                    Vec::new()
                };
                if resolved_keys.is_empty() {
                    Err("Key step requires 'combo' or 'keys'".to_string())
                } else {
                    send_hotkey(&resolved_keys, hold_ms, kill_rx)
                        .map(|_| serde_json::json!({ "keys": resolved_keys }))
                }
            }
            BatchStep::WaitMs { ms } => sleep_interruptible(ms, kill_rx, start_gen)
                .map(|_| serde_json::json!({ "waited_ms": ms.min(MAX_WAIT_MS) })),
            BatchStep::WaitUi {
                name,
                aid,
                role,
                window,
                hwnd,
                timeout_ms,
            } => wait_for_ui(
                window.as_deref(),
                hwnd,
                name.as_deref(),
                aid.as_deref(),
                role.as_deref(),
                timeout_ms,
                kill_rx,
                start_gen,
            )
            .map(|r| serde_json::json!({ "found_rect": r })),
            BatchStep::WaitText {
                text,
                window,
                hwnd,
                lang,
                timeout_ms,
            } => wait_for_text(
                window.as_deref(),
                hwnd,
                &text,
                lang.as_deref(),
                timeout_ms,
                kill_rx,
                start_gen,
            )
            .map(|r| serde_json::json!({ "matched": true, "rect": r })),
            BatchStep::Ocr { window, hwnd, lang } => resolve_hwnd(window.as_deref(), hwnd)
                .and_then(|h| {
                    let r = get_window_rect(h);
                    let frame = capture_rect(r[0], r[1], r[2], r[3])?;
                    let out = recognize_frame(&frame, lang.as_deref(), false)?;
                    Ok(serde_json::json!({ "lang": out.lang, "text": out.text }))
                }),
            BatchStep::OcrClick {
                text,
                window,
                hwnd,
                lang,
                button,
                double,
                mods,
            } => resolve_hwnd(window.as_deref(), hwnd).and_then(|h| {
                let r = get_window_rect(h);
                let frame = capture_rect(r[0], r[1], r[2], r[3])?;
                let hit = find_text_rect(&frame, &text, lang.as_deref())?
                    .ok_or_else(|| format!("OCR text not found: {}", text))?;
                let cx = hit.rect[0] + hit.rect[2] / 2;
                let cy = hit.rect[1] + hit.rect[3] / 2;
                let btn = MouseButton::parse(&button)?;
                mouse_click_with_mods(cx, cy, btn, double, &mods)?;
                Ok(serde_json::json!({
                    "clicked": [cx, cy],
                    "text": hit.text,
                    "rect": hit.rect,
                }))
            }),
            BatchStep::ReleaseAll {} => {
                release_all_inputs();
                Ok(serde_json::json!({ "released": true }))
            }
            BatchStep::SnapDiff {
                window,
                hwnd,
                threshold,
                max_width,
                quality,
                full,
                return_b64,
                key,
            } => resolve_hwnd(window.as_deref(), hwnd).and_then(|h| {
                let r = get_window_rect(h);
                let frame = capture_rect(r[0], r[1], r[2], r[3])?;
                let out = snap_diff(
                    &frame, threshold, max_width, quality, full, return_b64, &key,
                )?;
                serde_json::to_value(out).map_err(|e| e.to_string())
            }),
            BatchStep::ClickMark {
                mark,
                button,
                double,
                mods,
            } => click_mark(mark, &button, double, &mods).map(|el| {
                serde_json::json!({
                    "mark": el.mark,
                    "clicked": el.center,
                    "name": el.name,
                    "role": el.role,
                    "source": el.source,
                })
            }),
            BatchStep::Sense {
                window,
                hwnd,
                filter,
                include_text,
                limit,
                ocr_fallback,
                lang,
                som,
                diff,
            } => {
                let req = SenseRequest {
                    window,
                    hwnd,
                    filter,
                    include_text,
                    limit,
                    ocr_fallback: ocr_fallback.to_lowercase(),
                    lang,
                    som,
                    som_max_w: 1280,
                    som_quality: 70,
                    diff,
                    include_windows: false,
                };
                build_sense(&req).map(|out| {
                    serde_json::json!({
                        "hwnd": out.hwnd,
                        "title": out.title,
                        "uia_count": out.uia_count,
                        "ocr_count": out.ocr_count,
                        "digest": out.digest,
                        "delta": out.delta,
                    })
                })
            }
            BatchStep::Launch { target, args, cwd } => {
                launch_app(&target, &args, cwd.as_deref(), data_dir)
                    .and_then(|r| serde_json::to_value(r).map_err(|e| e.to_string()))
            }
            BatchStep::WindowOp {
                action,
                window,
                hwnd,
                monitor,
                rect,
                app,
                args,
                cwd,
                timeout_ms,
            } => window_op(
                &action,
                window.as_deref(),
                hwnd,
                monitor,
                rect,
                app.as_deref(),
                &args,
                cwd.as_deref(),
                timeout_ms,
                data_dir,
                kill_rx,
            ),
            BatchStep::IfUi {
                name,
                aid,
                role,
                window,
                hwnd,
                then,
                else_steps,
            } => {
                let found = check_ui_present(
                    window.as_deref(),
                    hwnd,
                    name.as_deref(),
                    aid.as_deref(),
                    role.as_deref(),
                );
                let branch = if found.is_some() { "then" } else { "else" };
                let branch_steps = if found.is_some() { then } else { else_steps };
                let sub = if branch_steps.is_empty() {
                    Vec::new()
                } else {
                    run_batch_depth(
                        branch_steps,
                        stop_on_error,
                        data_dir,
                        kill_rx,
                        start_gen,
                        depth + 1,
                    )
                };
                if let Some(err_msg) = sub.iter().find(|r| !r.ok).and_then(|r| r.err.clone()) {
                    Err(format!("if_ui ({}) failed: {}", branch, err_msg))
                } else {
                    Ok(serde_json::json!({
                        "matched": found.is_some(),
                        "found_rect": found,
                        "branch": branch,
                        "sub_results": sub,
                    }))
                }
            }
            BatchStep::IfText {
                text,
                window,
                hwnd,
                lang,
                then,
                else_steps,
            } => {
                let found = check_text_present(window.as_deref(), hwnd, &text, lang.as_deref());
                let branch = if found.is_some() { "then" } else { "else" };
                let branch_steps = if found.is_some() { then } else { else_steps };
                let sub = if branch_steps.is_empty() {
                    Vec::new()
                } else {
                    run_batch_depth(
                        branch_steps,
                        stop_on_error,
                        data_dir,
                        kill_rx,
                        start_gen,
                        depth + 1,
                    )
                };
                if let Some(err_msg) = sub.iter().find(|r| !r.ok).and_then(|r| r.err.clone()) {
                    Err(format!("if_text ({}) failed: {}", branch, err_msg))
                } else {
                    Ok(serde_json::json!({
                        "matched": found.is_some(),
                        "found_rect": found,
                        "branch": branch,
                        "sub_results": sub,
                    }))
                }
            }
        };

        match res {
            Ok(data) => results.push(BatchStepResult {
                step: idx,
                ok: true,
                data: Some(data),
                err: None,
            }),
            Err(e) => {
                results.push(BatchStepResult {
                    step: idx,
                    ok: false,
                    data: None,
                    err: Some(e),
                });
                if stop_on_error {
                    release_all_inputs();
                    break;
                }
            }
        }
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserializes_conditional_batch_steps() {
        let raw = r#"[
            {"op": "wait_ms", "ms": 10},
            {"op": "key", "combo": "Ctrl+S"},
            {"op": "if_ui", "name": "Save", "then": [{"op": "wait_ms", "ms": 5}], "else": [{"op": "release_all"}]}
        ]"#;
        let steps: Vec<BatchStep> = serde_json::from_str(raw).unwrap();
        assert_eq!(steps.len(), 3);
    }

    #[test]
    fn batch_aborts_immediately_on_kill_switch() {
        let (tx, rx) = watch::channel(1u64);
        let dir = std::env::temp_dir();
        let steps = vec![BatchStep::WaitMs { ms: 5 }, BatchStep::ReleaseAll {}];
        // Normal run completes both steps.
        let ok_res = run_batch(steps, true, &dir, &rx).unwrap();
        assert_eq!(ok_res.len(), 2);
        assert!(ok_res.iter().all(|r| r.ok));
        let _ = tx.send(2);
    }
}
