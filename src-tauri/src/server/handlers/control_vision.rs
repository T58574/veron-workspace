//! HTTP handlers for native app launching, window orchestration, Windows UI
//! Automation, WinRT OCR, semantic `/sense` + Set-of-Mark, template matching,
//! and pixel diffing — all guarded by Veron Bearer auth, Agent Control
//! capability toggles, global kill-switch, and audit logging.

use crate::control::batch::{run_batch, BatchStep};
use crate::control::input::{mouse_click_with_mods, send_hotkey, MouseButton};
use crate::control::ocr::{find_text_rect, recognize_frame};
use crate::control::overlay;
use crate::control::sense::{build_sense, click_mark, SenseRequest};
use crate::control::uia::{
    dump_ui_tree, format_compact, ui_click_by_id, ui_click_live, ui_set_value,
};
use crate::control::vision::{
    capture_rect, find_template_in_frame, record_diff_baseline, snap_diff,
};
use crate::control::window_ops::{
    get_window_rect, is_readonly_window_op, launch_app, resolve_hwnd, validate_launch_target,
    virtual_screen_rect, window_op,
};
use crate::server::{AppState, VeronError};
use axum::{extract::State, response::IntoResponse, Json};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

#[derive(Debug, Deserialize)]
pub struct LaunchPayload {
    pub target: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct WindowOpPayload {
    #[serde(alias = "action")]
    pub op: String,
    #[serde(default)]
    pub window: Option<String>,
    #[serde(default)]
    pub hwnd: Option<i64>,
    #[serde(default)]
    pub monitor: Option<usize>,
    #[serde(default)]
    pub rect: Option<[i32; 4]>,
    #[serde(default)]
    pub app: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default = "default_wait_timeout")]
    pub timeout_ms: u64,
}

fn default_wait_timeout() -> u64 {
    10_000
}

#[derive(Debug, Deserialize, Default)]
pub struct UiTreePayload {
    #[serde(default)]
    pub window: Option<String>,
    #[serde(default)]
    pub hwnd: Option<i64>,
    #[serde(default)]
    pub filter: Option<String>,
    #[serde(default)]
    pub all: bool,
    #[serde(default = "default_ui_limit")]
    pub limit: usize,
    #[serde(default = "default_true")]
    pub compact: bool,
}

fn default_ui_limit() -> usize {
    120
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize, Default)]
pub struct UiClickPayload {
    #[serde(default)]
    pub id: Option<usize>,
    #[serde(default)]
    pub window: Option<String>,
    #[serde(default)]
    pub hwnd: Option<i64>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub aid: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub double: bool,
    #[serde(default = "default_left")]
    pub button: String,
    #[serde(default)]
    pub invoke_only: bool,
}

fn default_left() -> String {
    "left".to_string()
}

#[derive(Debug, Deserialize, Default)]
pub struct UiSetPayload {
    #[serde(default)]
    pub window: Option<String>,
    #[serde(default)]
    pub hwnd: Option<i64>,
    #[serde(default)]
    pub id: Option<usize>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub aid: Option<String>,
    #[serde(default)]
    pub value: String,
}

#[derive(Debug, Deserialize, Default)]
pub struct OcrPayload {
    #[serde(default)]
    pub window: Option<String>,
    #[serde(default)]
    pub hwnd: Option<i64>,
    #[serde(default)]
    pub region: Option<[i32; 4]>,
    #[serde(default)]
    pub lang: Option<String>,
    #[serde(default)]
    pub lines: bool,
}

#[derive(Debug, Deserialize)]
pub struct OcrClickPayload {
    pub text: String,
    #[serde(default)]
    pub window: Option<String>,
    #[serde(default)]
    pub hwnd: Option<i64>,
    #[serde(default)]
    pub region: Option<[i32; 4]>,
    #[serde(default)]
    pub lang: Option<String>,
    #[serde(default = "default_left")]
    pub button: String,
    #[serde(default)]
    pub double: bool,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub mods: Vec<String>,
}

#[derive(Debug, Deserialize, Default)]
pub struct SensePayload {
    #[serde(default)]
    pub window: Option<String>,
    #[serde(default)]
    pub hwnd: Option<i64>,
    #[serde(default)]
    pub filter: Option<String>,
    #[serde(default, alias = "all")]
    pub include_text: bool,
    #[serde(default = "default_sense_limit")]
    pub limit: usize,
    #[serde(default = "default_ocr_auto", alias = "ocr")]
    pub ocr_fallback: String,
    #[serde(default)]
    pub lang: Option<String>,
    #[serde(default)]
    pub som: bool,
    #[serde(default = "default_som_width", alias = "max_width")]
    pub som_max_w: u32,
    #[serde(default = "default_som_quality", alias = "quality")]
    pub som_quality: u8,
    #[serde(default, alias = "delta")]
    pub diff: bool,
    #[serde(default = "default_true")]
    pub include_windows: bool,
    #[serde(default)]
    pub compact: bool,
}

fn default_sense_limit() -> usize {
    80
}
fn default_ocr_auto() -> String {
    "auto".to_string()
}
fn default_som_width() -> u32 {
    1280
}
fn default_som_quality() -> u8 {
    72
}

#[derive(Debug, Deserialize)]
pub struct ClickMarkPayload {
    pub mark: usize,
    #[serde(default = "default_left")]
    pub button: String,
    #[serde(default)]
    pub double: bool,
    #[serde(default)]
    pub mods: Vec<String>,
}

#[derive(Debug, Deserialize, Default)]
pub struct FindImagePayload {
    #[serde(default)]
    pub template: Option<String>,
    #[serde(default)]
    pub template_b64: Option<String>,
    #[serde(default)]
    pub window: Option<String>,
    #[serde(default)]
    pub hwnd: Option<i64>,
    #[serde(default)]
    pub region: Option<[i32; 4]>,
    #[serde(default = "default_tpl_threshold")]
    pub threshold: f32,
    #[serde(default)]
    pub click: bool,
    #[serde(default = "default_left")]
    pub button: String,
    #[serde(default)]
    pub double: bool,
    #[serde(default)]
    pub mods: Vec<String>,
}

fn default_tpl_threshold() -> f32 {
    0.82
}

#[derive(Debug, Deserialize, Default)]
pub struct SnapDiffPayload {
    #[serde(default)]
    pub window: Option<String>,
    #[serde(default)]
    pub hwnd: Option<i64>,
    #[serde(default)]
    pub region: Option<[i32; 4]>,
    #[serde(default = "default_diff_threshold")]
    pub threshold: f32,
    #[serde(default = "default_som_width")]
    pub max_width: u32,
    #[serde(default = "default_diff_quality")]
    pub quality: u8,
    #[serde(default)]
    pub full: bool,
    #[serde(default = "default_true")]
    pub return_b64: bool,
    #[serde(default = "default_diff_key")]
    pub key: String,
}

fn default_diff_threshold() -> f32 {
    0.5
}
fn default_diff_quality() -> u8 {
    68
}
fn default_diff_key() -> String {
    "default".to_string()
}

#[derive(Debug, Deserialize, Default)]
pub struct ClickAndDiffPayload {
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
    #[serde(default)]
    pub combo: Option<String>,
    #[serde(default)]
    pub keys: Option<Vec<String>>,
    #[serde(default = "default_left")]
    pub button: String,
    #[serde(default)]
    pub double: bool,
    #[serde(default)]
    pub mods: Vec<String>,
    #[serde(default)]
    pub window: Option<String>,
    #[serde(default)]
    pub hwnd: Option<i64>,
    #[serde(default)]
    pub region: Option<[i32; 4]>,
    #[serde(default = "default_cad_threshold")]
    pub threshold: f32,
    #[serde(default = "default_cad_width")]
    pub max_width: u32,
    #[serde(default = "default_som_quality")]
    pub quality: u8,
    #[serde(default)]
    pub full: bool,
    #[serde(default = "default_true")]
    pub return_b64: bool,
    #[serde(default = "default_cad_wait")]
    pub wait_ms: u64,
    #[serde(default = "default_cad_key")]
    pub key: String,
}

fn default_cad_threshold() -> f32 {
    0.3
}
fn default_cad_width() -> u32 {
    960
}
fn default_cad_wait() -> u64 {
    180
}
fn default_cad_key() -> String {
    "cad".to_string()
}

fn resolve_target_rect(
    region: Option<[i32; 4]>,
    window: Option<&str>,
    hwnd: Option<i64>,
) -> Result<[i32; 4], String> {
    if let Some(r) = region {
        if r[2] <= 0 || r[3] <= 0 {
            return Err(format!("Invalid region dimensions: {:?}", r));
        }
        return Ok(r);
    }
    if matches!(
        window
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("screen") | Some("all")
    ) {
        return Ok(virtual_screen_rect());
    }
    let h = resolve_hwnd(window, hwnd)?;
    Ok(get_window_rect(h))
}

/// POST /api/control/launch — Native application/URL launch without PowerShell.
pub async fn launch_app_handler(
    State(state): State<AppState>,
    Json(payload): Json<LaunchPayload>,
) -> Result<impl IntoResponse, VeronError> {
    state
        .control
        .ensure_input_allowed()
        .map_err(VeronError::forbidden)?;

    let t0 = Instant::now();
    let data_dir = state.manager.paths().root().to_path_buf();
    let target = payload.target.clone();
    let args = payload.args.clone();
    let cwd = payload.cwd.clone();

    let res =
        tokio::task::spawn_blocking(move || launch_app(&target, &args, cwd.as_deref(), &data_dir))
            .await
            .map_err(|e| VeronError::internal(format!("Launch task failed: {}", e)))?
            .map_err(VeronError::bad_request)?;

    state.control.record_audit(
        "launch",
        true,
        &format!("{} ({})", res.launched, res.method),
    );
    Ok(Json(json!({
        "ok": true,
        "launched": res.launched,
        "alias": res.alias,
        "pid": res.pid,
        "method": res.method,
        "elapsed_ms": t0.elapsed().as_millis() as u64,
    })))
}

/// POST /api/control/windows/op — Window management and native app launch.
pub async fn window_op_handler(
    State(state): State<AppState>,
    Json(payload): Json<WindowOpPayload>,
) -> Result<impl IntoResponse, VeronError> {
    if is_readonly_window_op(&payload.op) {
        state
            .control
            .ensure_screen_allowed()
            .map_err(VeronError::forbidden)?;
    } else {
        state
            .control
            .ensure_input_allowed()
            .map_err(VeronError::forbidden)?;
    }

    let t0 = Instant::now();
    let data_dir = state.manager.paths().root().to_path_buf();
    let kill_rx = state.control.subscribe_kill();
    let op_audit = payload.op.clone();

    let res = tokio::task::spawn_blocking(move || {
        window_op(
            &payload.op,
            payload.window.as_deref(),
            payload.hwnd,
            payload.monitor,
            payload.rect,
            payload.app.as_deref(),
            &payload.args,
            payload.cwd.as_deref(),
            payload.timeout_ms,
            &data_dir,
            &kill_rx,
        )
    })
    .await
    .map_err(|e| VeronError::internal(format!("Window op task failed: {}", e)))?
    .map_err(VeronError::bad_request)?;

    state.control.record_audit("window_op", true, &op_audit);
    Ok(Json(json!({
        "ok": true,
        "result": res,
        "elapsed_ms": t0.elapsed().as_millis() as u64,
    })))
}

/// POST /api/control/ui-tree — Dump Windows UI Automation tree of a window.
pub async fn ui_tree_handler(
    State(state): State<AppState>,
    Json(payload): Json<UiTreePayload>,
) -> Result<impl IntoResponse, VeronError> {
    state
        .control
        .ensure_screen_allowed()
        .map_err(VeronError::forbidden)?;

    let t0 = Instant::now();
    let snap = tokio::task::spawn_blocking(move || {
        let hwnd = resolve_hwnd(payload.window.as_deref(), payload.hwnd)?;
        dump_ui_tree(hwnd, payload.all, payload.filter.as_deref(), payload.limit)
    })
    .await
    .map_err(|e| VeronError::internal(format!("UI tree task failed: {}", e)))?
    .map_err(VeronError::bad_request)?;

    state.control.record_audit(
        "ui_tree",
        true,
        &format!("hwnd={} items={}", snap.hwnd, snap.items.len()),
    );

    if payload.compact {
        Ok(Json(json!({
            "ok": true,
            "hwnd": snap.hwnd,
            "count": snap.items.len(),
            "text": format_compact(&snap).trim_end(),
            "elapsed_ms": t0.elapsed().as_millis() as u64,
        })))
    } else {
        Ok(Json(json!({
            "ok": true,
            "tree": snap,
            "elapsed_ms": t0.elapsed().as_millis() as u64,
        })))
    }
}

/// POST /api/control/ui-click — Click a UIA element by cached ID or live query.
pub async fn ui_click_handler(
    State(state): State<AppState>,
    Json(payload): Json<UiClickPayload>,
) -> Result<impl IntoResponse, VeronError> {
    state
        .control
        .ensure_input_allowed()
        .map_err(VeronError::forbidden)?;

    let t0 = Instant::now();
    let res: Value = tokio::task::spawn_blocking(move || {
        if let Some(id) = payload.id {
            let item = ui_click_by_id(id, payload.double, &payload.button)?;
            Ok::<Value, String>(json!({
                "ok": true,
                "id": id,
                "name": item.name,
                "rect": item.rect,
            }))
        } else {
            let hwnd = resolve_hwnd(payload.window.as_deref(), payload.hwnd)?;
            let rect = ui_click_live(
                hwnd,
                payload.name.as_deref(),
                payload.aid.as_deref(),
                payload.role.as_deref(),
                payload.invoke_only,
            )?;
            Ok(json!({
                "ok": true,
                "hwnd": hwnd,
                "rect": rect,
            }))
        }
    })
    .await
    .map_err(|e| VeronError::internal(format!("UI click task failed: {}", e)))?
    .map_err(VeronError::bad_request)?;

    state.control.record_audit("ui_click", true, "ok");
    let mut out = res;
    if let Some(obj) = out.as_object_mut() {
        obj.insert(
            "elapsed_ms".to_string(),
            json!(t0.elapsed().as_millis() as u64),
        );
    }
    Ok(Json(out))
}

/// POST /api/control/ui-set — Set value of a UIA input element.
pub async fn ui_set_handler(
    State(state): State<AppState>,
    Json(payload): Json<UiSetPayload>,
) -> Result<impl IntoResponse, VeronError> {
    state
        .control
        .ensure_input_allowed()
        .map_err(VeronError::forbidden)?;

    let t0 = Instant::now();
    let kill_rx = state.control.subscribe_kill();
    let len = payload.value.chars().count();
    let msg = tokio::task::spawn_blocking(move || {
        let hwnd = resolve_hwnd(payload.window.as_deref(), payload.hwnd)?;
        ui_set_value(
            hwnd,
            payload.id,
            payload.name.as_deref(),
            payload.aid.as_deref(),
            &payload.value,
            &kill_rx,
        )
    })
    .await
    .map_err(|e| VeronError::internal(format!("UI set task failed: {}", e)))?
    .map_err(VeronError::bad_request)?;

    state
        .control
        .record_audit("ui_set", true, &format!("{} chars", len));
    Ok(Json(json!({
        "ok": true,
        "msg": msg,
        "elapsed_ms": t0.elapsed().as_millis() as u64,
    })))
}

/// POST /api/control/ocr — Run WinRT OCR on a window or screen region.
pub async fn ocr_handler(
    State(state): State<AppState>,
    Json(payload): Json<OcrPayload>,
) -> Result<impl IntoResponse, VeronError> {
    state
        .control
        .ensure_screen_allowed()
        .map_err(VeronError::forbidden)?;

    let t0 = Instant::now();
    let out = tokio::task::spawn_blocking(move || {
        let r = resolve_target_rect(payload.region, payload.window.as_deref(), payload.hwnd)?;
        let frame = capture_rect(r[0], r[1], r[2], r[3])?;
        recognize_frame(&frame, payload.lang.as_deref(), payload.lines)
    })
    .await
    .map_err(|e| VeronError::internal(format!("OCR task failed: {}", e)))?
    .map_err(VeronError::bad_request)?;

    state.control.record_audit(
        "ocr",
        true,
        &format!("lang={} chars={}", out.lang, out.text.chars().count()),
    );
    let mut val = serde_json::to_value(out).map_err(|e| VeronError::internal(e.to_string()))?;
    if let Some(obj) = val.as_object_mut() {
        obj.insert("ok".to_string(), json!(true));
        obj.insert(
            "elapsed_ms".to_string(),
            json!(t0.elapsed().as_millis() as u64),
        );
    }
    Ok(Json(val))
}

/// POST /api/control/ocr-click — Locate text via WinRT OCR and optionally click it.
pub async fn ocr_click_handler(
    State(state): State<AppState>,
    Json(payload): Json<OcrClickPayload>,
) -> Result<impl IntoResponse, VeronError> {
    state
        .control
        .ensure_screen_allowed()
        .map_err(VeronError::forbidden)?;
    if !payload.dry_run {
        state
            .control
            .ensure_input_allowed()
            .map_err(VeronError::forbidden)?;
    }

    let query = payload.text.trim().to_string();
    if query.is_empty() {
        return Err(VeronError::bad_request("Missing required 'text'"));
    }

    let t0 = Instant::now();
    let dry_run = payload.dry_run;
    let query_audit = query.clone();
    let res = tokio::task::spawn_blocking(move || {
        let r = resolve_target_rect(payload.region, payload.window.as_deref(), payload.hwnd)?;
        let frame = capture_rect(r[0], r[1], r[2], r[3])?;
        let hit = find_text_rect(&frame, &query, payload.lang.as_deref())?;
        let Some(hit) = hit else {
            return Ok(None);
        };
        let cx = hit.rect[0] + hit.rect[2] / 2;
        let cy = hit.rect[1] + hit.rect[3] / 2;
        if !payload.dry_run {
            let btn = MouseButton::parse(&payload.button)?;
            mouse_click_with_mods(cx, cy, btn, payload.double, &payload.mods)?;
        }
        Ok::<Option<Value>, String>(Some(json!({
            "ok": true,
            "found": true,
            "clicked": !payload.dry_run,
            "x": cx,
            "y": cy,
            "text": hit.text,
            "rect": hit.rect,
        })))
    })
    .await
    .map_err(|e| VeronError::internal(format!("OCR click task failed: {}", e)))?
    .map_err(VeronError::bad_request)?;

    match res {
        Some(mut val) => {
            state.control.record_audit(
                "ocr_click",
                true,
                &format!("'{}' dry_run={}", query_audit, dry_run),
            );
            if let Some(obj) = val.as_object_mut() {
                obj.insert(
                    "elapsed_ms".to_string(),
                    json!(t0.elapsed().as_millis() as u64),
                );
            }
            Ok(Json(val))
        }
        None => Err(VeronError::not_found(format!(
            "Text not found via OCR: {}",
            query_audit
        ))),
    }
}

/// POST /api/control/sense — Semantic screen translator (UIA + auto OCR + Set-of-Mark + delta).
pub async fn sense_handler(
    State(state): State<AppState>,
    Json(payload): Json<SensePayload>,
) -> Result<impl IntoResponse, VeronError> {
    state
        .control
        .ensure_screen_allowed()
        .map_err(VeronError::forbidden)?;

    let t0 = Instant::now();
    let compact = payload.compact;
    let req = SenseRequest {
        window: payload.window,
        hwnd: payload.hwnd,
        filter: payload.filter,
        include_text: payload.include_text,
        limit: payload.limit,
        ocr_fallback: payload.ocr_fallback.to_lowercase(),
        lang: payload.lang,
        som: payload.som,
        som_max_w: payload.som_max_w,
        som_quality: payload.som_quality,
        diff: payload.diff,
        include_windows: payload.include_windows,
    };

    let out = tokio::task::spawn_blocking(move || build_sense(&req))
        .await
        .map_err(|e| VeronError::internal(format!("Sense task failed: {}", e)))?
        .map_err(VeronError::bad_request)?;

    state.control.record_audit(
        "sense",
        true,
        &format!(
            "hwnd={} uia={} ocr={} som={}",
            out.hwnd,
            out.uia_count,
            out.ocr_count,
            out.som_b64.is_some()
        ),
    );

    if compact {
        Ok(Json(json!({
            "ok": true,
            "hwnd": out.hwnd,
            "title": out.title,
            "rect": out.rect,
            "uia_count": out.uia_count,
            "ocr_count": out.ocr_count,
            "digest": out.digest,
            "delta": out.delta,
            "windows": out.windows,
            "som_size": out.som_size,
            "som_b64": out.som_b64,
            "elapsed_ms": t0.elapsed().as_millis() as u64,
        })))
    } else {
        Ok(Json(json!({
            "ok": true,
            "sense": out,
            "elapsed_ms": t0.elapsed().as_millis() as u64,
        })))
    }
}

/// POST /api/control/click-mark — Click a numbered `[mark]` from the latest `/api/control/sense`.
pub async fn click_mark_handler(
    State(state): State<AppState>,
    Json(payload): Json<ClickMarkPayload>,
) -> Result<impl IntoResponse, VeronError> {
    state
        .control
        .ensure_input_allowed()
        .map_err(VeronError::forbidden)?;

    let t0 = Instant::now();
    let el = tokio::task::spawn_blocking(move || {
        click_mark(payload.mark, &payload.button, payload.double, &payload.mods)
    })
    .await
    .map_err(|e| VeronError::internal(format!("Click-mark task failed: {}", e)))?
    .map_err(VeronError::bad_request)?;

    state.control.record_audit(
        "click_mark",
        true,
        &format!("[{}] {} \"{}\"", el.mark, el.role, el.name),
    );
    Ok(Json(json!({
        "ok": true,
        "mark": el.mark,
        "clicked": el.center,
        "element": el,
        "elapsed_ms": t0.elapsed().as_millis() as u64,
    })))
}

/// POST /api/control/find-image — Coarse-to-fine template matching (+ optional click).
pub async fn find_image_handler(
    State(state): State<AppState>,
    Json(payload): Json<FindImagePayload>,
) -> Result<impl IntoResponse, VeronError> {
    state
        .control
        .ensure_screen_allowed()
        .map_err(VeronError::forbidden)?;
    if payload.click {
        state
            .control
            .ensure_input_allowed()
            .map_err(VeronError::forbidden)?;
    }

    let t0 = Instant::now();
    let do_click = payload.click;
    let res = tokio::task::spawn_blocking(move || {
        let r = resolve_target_rect(payload.region, payload.window.as_deref(), payload.hwnd)?;
        let frame = capture_rect(r[0], r[1], r[2], r[3])?;
        let hit = find_template_in_frame(
            &frame,
            payload.template.as_deref(),
            payload.template_b64.as_deref(),
            payload.threshold,
        )?;
        if let Some(m) = hit {
            if payload.click {
                let btn = MouseButton::parse(&payload.button)?;
                mouse_click_with_mods(m.x, m.y, btn, payload.double, &payload.mods)?;
            }
            Ok::<Value, String>(json!({
                "ok": true,
                "found": true,
                "clicked": payload.click,
                "x": m.x,
                "y": m.y,
                "rect": m.rect,
                "score": m.score,
            }))
        } else {
            Ok(json!({
                "ok": true,
                "found": false,
            }))
        }
    })
    .await
    .map_err(|e| VeronError::internal(format!("Find-image task failed: {}", e)))?
    .map_err(VeronError::bad_request)?;

    state.control.record_audit(
        "find_image",
        true,
        &format!(
            "found={} click={}",
            res["found"].as_bool().unwrap_or(false),
            do_click
        ),
    );
    let mut out = res;
    if let Some(obj) = out.as_object_mut() {
        obj.insert(
            "elapsed_ms".to_string(),
            json!(t0.elapsed().as_millis() as u64),
        );
    }
    Ok(Json(out))
}

/// POST /api/control/snap-diff — Pixel-diff current window/region against previous frame.
pub async fn snap_diff_handler(
    State(state): State<AppState>,
    Json(payload): Json<SnapDiffPayload>,
) -> Result<impl IntoResponse, VeronError> {
    state
        .control
        .ensure_screen_allowed()
        .map_err(VeronError::forbidden)?;

    let t0 = Instant::now();
    let res = tokio::task::spawn_blocking(move || {
        let r = resolve_target_rect(payload.region, payload.window.as_deref(), payload.hwnd)?;
        let frame = capture_rect(r[0], r[1], r[2], r[3])?;
        snap_diff(
            &frame,
            payload.threshold,
            payload.max_width,
            payload.quality,
            payload.full,
            payload.return_b64,
            &payload.key,
        )
    })
    .await
    .map_err(|e| VeronError::internal(format!("Snap-diff task failed: {}", e)))?
    .map_err(VeronError::bad_request)?;

    state.control.record_audit(
        "snap_diff",
        true,
        &format!("changed={} pct={}", res.changed, res.pct),
    );
    let mut val = serde_json::to_value(res).map_err(|e| VeronError::internal(e.to_string()))?;
    if let Some(obj) = val.as_object_mut() {
        obj.insert("ok".to_string(), json!(true));
        obj.insert(
            "elapsed_ms".to_string(),
            json!(t0.elapsed().as_millis() as u64),
        );
    }
    Ok(Json(val))
}

/// POST /api/control/click-and-diff — Capture baseline, click or press hotkey, wait, and return visual diff.
pub async fn click_and_diff_handler(
    State(state): State<AppState>,
    Json(payload): Json<ClickAndDiffPayload>,
) -> Result<impl IntoResponse, VeronError> {
    state
        .control
        .ensure_screen_allowed()
        .map_err(VeronError::forbidden)?;
    state
        .control
        .ensure_input_allowed()
        .map_err(VeronError::forbidden)?;

    let t0 = Instant::now();
    let kill_rx = state.control.subscribe_kill();

    let res = tokio::task::spawn_blocking(move || {
        let target_rect =
            resolve_target_rect(payload.region, payload.window.as_deref(), payload.hwnd)?;
        let before = capture_rect(
            target_rect[0],
            target_rect[1],
            target_rect[2],
            target_rect[3],
        )?;
        record_diff_baseline(&before, &payload.key);

        if let Some(ref keys) = payload.keys.filter(|k| !k.is_empty()) {
            send_hotkey(keys, 0, &kill_rx)?;
        } else if let Some(combo) = payload
            .combo
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let keys: Vec<String> = combo
                .split('+')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            send_hotkey(&keys, 0, &kill_rx)?;
        } else if let (Some(x), Some(y)) = (payload.x, payload.y) {
            let btn = MouseButton::parse(&payload.button)?;
            mouse_click_with_mods(x, y, btn, payload.double, &payload.mods)?;
        } else {
            return Err("Expected either (x, y), combo, or keys".to_string());
        }

        let start_gen = *kill_rx.borrow();
        let mut remaining = payload.wait_ms.min(5_000);
        while remaining > 0 {
            if *kill_rx.borrow() != start_gen {
                return Err("click_and_diff aborted by kill-switch".to_string());
            }
            let slice = remaining.min(50);
            std::thread::sleep(Duration::from_millis(slice));
            remaining -= slice;
        }

        let after = capture_rect(
            target_rect[0],
            target_rect[1],
            target_rect[2],
            target_rect[3],
        )?;
        snap_diff(
            &after,
            payload.threshold,
            payload.max_width,
            payload.quality,
            payload.full,
            payload.return_b64,
            &payload.key,
        )
    })
    .await
    .map_err(|e| VeronError::internal(format!("Click-and-diff task failed: {}", e)))?
    .map_err(VeronError::bad_request)?;

    state.control.record_audit(
        "click_and_diff",
        true,
        &format!("changed={} pct={}", res.changed, res.pct),
    );
    let mut val = serde_json::to_value(res).map_err(|e| VeronError::internal(e.to_string()))?;
    if let Some(obj) = val.as_object_mut() {
        obj.insert("ok".to_string(), json!(true));
        obj.insert(
            "elapsed_ms".to_string(),
            json!(t0.elapsed().as_millis() as u64),
        );
    }
    Ok(Json(val))
}

#[derive(Debug, Deserialize)]
pub struct BatchPayload {
    pub steps: Vec<BatchStep>,
    #[serde(default)]
    pub keep_going: bool,
    #[serde(default)]
    pub return_delta: bool,
    #[serde(default)]
    pub window: Option<String>,
    #[serde(default)]
    pub hwnd: Option<i64>,
}

/// POST /api/control/batch — Execute a conditional sequence of desktop control steps.
pub async fn batch_handler(
    State(state): State<AppState>,
    Json(payload): Json<BatchPayload>,
) -> Result<impl IntoResponse, VeronError> {
    state
        .control
        .ensure_screen_allowed()
        .map_err(VeronError::forbidden)?;
    state
        .control
        .ensure_input_allowed()
        .map_err(VeronError::forbidden)?;

    let t0 = Instant::now();
    let step_count = payload.steps.len();
    let data_dir = state.manager.paths().root().to_path_buf();
    let kill_rx = state.control.subscribe_kill();

    let (results, delta) = tokio::task::spawn_blocking(move || {
        let stop_on_error = !payload.keep_going;
        let res = run_batch(payload.steps, stop_on_error, &data_dir, &kill_rx)?;
        let delta_val = if payload.return_delta {
            let req = SenseRequest {
                window: payload.window,
                hwnd: payload.hwnd,
                diff: true,
                include_windows: false,
                ..Default::default()
            };
            build_sense(&req).ok().map(|s| {
                json!({
                    "hwnd": s.hwnd,
                    "title": s.title,
                    "delta": s.delta,
                    "digest": s.digest,
                })
            })
        } else {
            None
        };
        Ok::<_, String>((res, delta_val))
    })
    .await
    .map_err(|e| VeronError::internal(format!("Batch task failed: {}", e)))?
    .map_err(VeronError::bad_request)?;

    let ok_all = results.iter().all(|r| r.ok);
    state.control.record_audit(
        "batch",
        true,
        &format!("steps={} ok={}", step_count, ok_all),
    );
    Ok(Json(json!({
        "ok": ok_all,
        "results": results,
        "delta": delta,
        "elapsed_ms": t0.elapsed().as_millis() as u64,
    })))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppAliasEntry {
    pub alias: String,
    pub target: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SaveAppsPayload {
    pub apps: Vec<AppAliasEntry>,
}

/// GET /api/control/apps — Read `<data_dir>/apps.json` alias definitions.
pub async fn get_apps_handler(State(state): State<AppState>) -> impl IntoResponse {
    let apps_path = state.manager.paths().root().join("apps.json");
    let mut entries: Vec<AppAliasEntry> = Vec::new();
    if let Ok(raw) = std::fs::read_to_string(&apps_path) {
        if let Ok(map) = serde_json::from_str::<serde_json::Map<String, Value>>(&raw) {
            for (alias, val) in map {
                if let Some(target) = val.as_str() {
                    entries.push(AppAliasEntry {
                        alias,
                        target: target.to_string(),
                        args: Vec::new(),
                        cwd: None,
                    });
                } else if let Some(obj) = val.as_object() {
                    if let Some(target) = obj
                        .get("path")
                        .or_else(|| obj.get("target"))
                        .and_then(|v| v.as_str())
                    {
                        let args = obj
                            .get("args")
                            .and_then(|v| v.as_array())
                            .map(|a| {
                                a.iter()
                                    .filter_map(|i| i.as_str().map(str::to_string))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let cwd = obj.get("cwd").and_then(|v| v.as_str()).map(str::to_string);
                        entries.push(AppAliasEntry {
                            alias,
                            target: target.to_string(),
                            args,
                            cwd,
                        });
                    }
                }
            }
        }
    }
    entries.sort_by_key(|a| a.alias.to_lowercase());
    Json(json!({
        "apps": entries,
        "path": apps_path.to_string_lossy(),
    }))
}

/// POST /api/control/apps — Validate and atomically save `<data_dir>/apps.json`.
pub async fn save_apps_handler(
    State(state): State<AppState>,
    Json(payload): Json<SaveAppsPayload>,
) -> Result<impl IntoResponse, VeronError> {
    let mut map = serde_json::Map::new();
    for item in payload.apps {
        let alias = item.alias.trim().to_string();
        if alias.is_empty() || alias.chars().any(|c| c.is_control()) {
            return Err(VeronError::bad_request("App alias cannot be empty"));
        }
        let target = validate_launch_target(&item.target).map_err(VeronError::bad_request)?;
        let cwd = item
            .cwd
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if item.args.is_empty() && cwd.is_none() {
            map.insert(alias, Value::String(target));
        } else {
            let mut obj = serde_json::Map::new();
            obj.insert("path".to_string(), Value::String(target));
            if !item.args.is_empty() {
                obj.insert(
                    "args".to_string(),
                    Value::Array(item.args.into_iter().map(Value::String).collect()),
                );
            }
            if let Some(c) = cwd {
                obj.insert("cwd".to_string(), Value::String(c));
            }
            map.insert(alias, Value::Object(obj));
        }
    }

    let apps_path = state.manager.paths().root().join("apps.json");
    if let Some(parent) = apps_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let body = serde_json::to_string_pretty(&Value::Object(map))
        .map_err(|e| VeronError::internal(e.to_string()))?;
    let tmp_path = apps_path.with_extension("json.tmp");
    std::fs::write(&tmp_path, body.as_bytes())
        .map_err(|e| VeronError::internal(format!("Failed to write apps.json: {}", e)))?;
    std::fs::rename(&tmp_path, &apps_path)
        .map_err(|e| VeronError::internal(format!("Failed to replace apps.json: {}", e)))?;

    state
        .control
        .record_audit("settings_update", true, "apps.json updated");
    Ok(Json(json!({ "ok": true })))
}

#[derive(Debug, Deserialize, Default)]
pub struct OverlayControlPayload {
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub ttl_ms: Option<u64>,
    #[serde(default)]
    pub edge: Option<bool>,
}

/// GET /api/control/overlay — Read on-screen agent indicator status.
pub async fn get_overlay_handler() -> impl IntoResponse {
    Json(overlay::get_status())
}

/// POST /api/control/overlay — Pulse or hide on-screen agent indicator.
pub async fn set_overlay_handler(
    State(state): State<AppState>,
    Json(payload): Json<OverlayControlPayload>,
) -> impl IntoResponse {
    if let Some(edge) = payload.edge {
        overlay::set_edge(edge);
    }
    match payload
        .mode
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("off") | Some("hide") => overlay::set_off(),
        _ => {
            let ttl = payload.ttl_ms.unwrap_or(overlay::DEFAULT_ACTIVE_TTL_MS);
            match payload
                .kind
                .as_deref()
                .map(|s| s.trim().to_ascii_lowercase())
                .as_deref()
            {
                Some("voice") => overlay::pulse_voice(ttl, payload.label.as_deref()),
                Some("observe") => {
                    if state.manager.get_settings().control_overlay_enabled {
                        overlay::pulse_agent(
                            overlay::OverlayKind::Observe,
                            ttl,
                            payload.label.as_deref(),
                        );
                    }
                }
                _ => {
                    if state.manager.get_settings().control_overlay_enabled {
                        overlay::pulse_agent(
                            overlay::OverlayKind::Control,
                            ttl,
                            payload.label.as_deref(),
                        );
                    }
                }
            }
        }
    }
    Json(overlay::get_status())
}
