//! HTTP & WebSocket handlers for Agent PC Control, Managed Browser CDP Proxy,
//! and SSH auto-provisioning of `~/.gemini/config/mcp_config.json` on dev servers.

use crate::control::browser_cdp::{
    active_browser_port, get_browser_status, is_safe_cdp_subpath, rewrite_cdp_json,
    start_managed_browser, stop_managed_browser_sync,
};
use crate::control::input::{
    focus_window, list_windows, mouse_click, mouse_drag, mouse_move, mouse_scroll,
    release_all_inputs, resolve_coords, send_hotkey, type_text, MouseButton,
};
use crate::control::screen::{capture_screen, list_monitors};
use crate::control::ControlMode;
use crate::remote_exec::{
    b64_literal, mcp_instructions_block, run_remote_python, sync_remote_gemini_md_block,
};
use crate::server::{AppState, VeronError};
use crate::session::RemoteServer;
use axum::{
    body::Body,
    extract::{
        ws::{Message as AxumWsMsg, WebSocket, WebSocketUpgrade},
        Path, Query, State,
    },
    http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    Json,
};
use base64::Engine;
use futures::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message as TungWsMsg;

const PLAYWRIGHT_MCP_VERSION: &str = "0.0.88";

#[derive(Debug, Deserialize, Default)]
pub struct UpdateControlSettingsPayload {
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub screen_enabled: Option<bool>,
    #[serde(default)]
    pub input_enabled: Option<bool>,
    #[serde(default)]
    pub browser_enabled: Option<bool>,
    #[serde(default)]
    pub kill_hotkey: Option<String>,
    #[serde(default)]
    pub browser_path: Option<String>,
    #[serde(default)]
    pub browser_cdp_port: Option<Option<u16>>,
    #[serde(default)]
    pub screenshot_max_width: Option<u32>,
    #[serde(default)]
    pub screenshot_quality: Option<u8>,
    #[serde(default)]
    pub overlay_enabled: Option<bool>,
}

#[derive(Debug, Deserialize, Default)]
pub struct ScreenshotQuery {
    #[serde(default)]
    pub monitor_id: Option<String>,
    #[serde(default)]
    pub window_only: Option<bool>,
    #[serde(default)]
    pub max_width: Option<u32>,
    #[serde(default)]
    pub quality: Option<u8>,
    #[serde(default)]
    pub format: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct FocusWindowPayload {
    pub hwnd: i64,
}

#[derive(Debug, Deserialize)]
pub struct AuditQuery {
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum InputActionPayload {
    Move {
        x: f64,
        y: f64,
        #[serde(default = "default_coord_space")]
        coord_space: String,
    },
    Click {
        x: f64,
        y: f64,
        #[serde(default = "default_coord_space")]
        coord_space: String,
        #[serde(default = "default_mouse_button")]
        button: String,
        #[serde(default)]
        double: bool,
    },
    Drag {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        #[serde(default = "default_coord_space")]
        coord_space: String,
        #[serde(default = "default_mouse_button")]
        button: String,
        #[serde(default = "default_drag_steps")]
        steps: u32,
        #[serde(default = "default_drag_duration_ms")]
        duration_ms: u64,
    },
    Scroll {
        #[serde(default)]
        x: Option<f64>,
        #[serde(default)]
        y: Option<f64>,
        #[serde(default = "default_coord_space")]
        coord_space: String,
        #[serde(default)]
        delta_x: i32,
        #[serde(default)]
        delta_y: i32,
    },
    Type {
        text: String,
    },
    Key {
        keys: Vec<String>,
        #[serde(default)]
        hold_ms: u64,
    },
    ReleaseAll,
}

fn default_coord_space() -> String {
    "capture".to_string()
}
fn default_mouse_button() -> String {
    "left".to_string()
}
fn default_drag_steps() -> u32 {
    12
}
fn default_drag_duration_ms() -> u64 {
    250
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteControlStatusResponse {
    pub server_id: String,
    pub bridge_installed: bool,
    pub bridge_path: Option<String>,
    pub bridge_supports_mcp: bool,
    pub node_available: bool,
    pub npm_available: bool,
    pub playwright_installed: bool,
    pub playwright_version: String,
    pub mcp_config_path: String,
    pub mcp_config_exists: bool,
    pub mcp_config_error: Option<String>,
    pub veron_pc_configured: bool,
    pub veron_browser_configured: bool,
    #[serde(default)]
    pub gemini_md_configured: bool,
}

#[derive(Debug, Deserialize, Default)]
pub struct ProvisionControlPayload {
    #[serde(default = "default_true")]
    pub enable_pc: bool,
    #[serde(default = "default_true")]
    pub enable_browser: bool,
    #[serde(default = "default_true")]
    pub install_playwright: bool,
    #[serde(default = "default_true")]
    pub install_agent_instructions: bool,
    #[serde(default)]
    pub remove: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProvisionControlResponse {
    pub success: bool,
    pub mcp_config_path: String,
    pub veron_pc_configured: bool,
    pub veron_browser_configured: bool,
    pub playwright_installed: bool,
    pub playwright_message: Option<String>,
    pub backup_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_instructions_path: Option<String>,
    pub message: String,
}

pub async fn get_control_status_handler(State(state): State<AppState>) -> impl IntoResponse {
    Json(state.control.status().await)
}

pub async fn update_control_settings_handler(
    State(state): State<AppState>,
    Json(payload): Json<UpdateControlSettingsPayload>,
) -> Result<impl IntoResponse, VeronError> {
    let mut settings = state.manager.get_settings();
    if let Some(mode_raw) = payload.mode {
        let mode = ControlMode::parse(&mode_raw);
        settings.control_mode = mode.as_str().to_string();
    }
    if let Some(v) = payload.screen_enabled {
        settings.control_screen_enabled = v;
    }
    if let Some(v) = payload.input_enabled {
        settings.control_input_enabled = v;
    }
    if let Some(v) = payload.browser_enabled {
        settings.control_browser_enabled = v;
    }
    let mut hotkey_changed = false;
    if let Some(hk) = payload.kill_hotkey {
        let trimmed = hk.trim().to_string();
        if !trimmed.is_empty() {
            crate::control::input::parse_hotkey_spec(&trimmed).map_err(VeronError::bad_request)?;
            settings.control_kill_hotkey = Some(trimmed);
        } else {
            settings.control_kill_hotkey = None;
        }
        hotkey_changed = true;
    }
    if let Some(path) = payload.browser_path {
        let trimmed = path.trim().to_string();
        settings.control_browser_path = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
    }
    if let Some(port_opt) = payload.browser_cdp_port {
        settings.control_browser_cdp_port = port_opt.filter(|&p| p >= 1024);
    }
    if let Some(w) = payload.screenshot_max_width {
        settings.control_screenshot_max_width = w.clamp(640, 3840);
    }
    if let Some(q) = payload.screenshot_quality {
        settings.control_screenshot_quality = q.clamp(30, 95);
    }
    if let Some(overlay) = payload.overlay_enabled {
        settings.control_overlay_enabled = overlay;
        crate::control::overlay::set_enabled(overlay);
    }

    let next_hotkey = settings.control_kill_hotkey.clone();
    state.manager.update_settings(settings);
    if hotkey_changed {
        state.control.notify_hotkey_changed(next_hotkey);
    }
    state.control.record_audit(
        "settings_update",
        true,
        &format!("mode={}", state.control.mode().as_str()),
    );

    Ok(Json(state.control.status().await))
}

pub async fn panic_control_handler(State(state): State<AppState>) -> impl IntoResponse {
    state.control.trigger_kill_switch("api_panic");
    Json(state.control.status().await)
}

pub async fn get_control_audit_handler(
    State(state): State<AppState>,
    Query(query): Query<AuditQuery>,
) -> impl IntoResponse {
    let entries = state.control.get_audit(query.limit.unwrap_or(50));
    Json(serde_json::json!({ "entries": entries }))
}

pub async fn clear_control_audit_handler(State(state): State<AppState>) -> impl IntoResponse {
    state.control.clear_audit();
    Json(serde_json::json!({ "success": true }))
}

pub async fn get_monitors_handler(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, VeronError> {
    state
        .control
        .ensure_screen_allowed()
        .map_err(VeronError::forbidden)?;
    let monitors = tokio::task::spawn_blocking(list_monitors)
        .await
        .map_err(|e| VeronError::internal(format!("Monitor scan task failed: {}", e)))?
        .map_err(VeronError::internal)?;
    Ok(Json(serde_json::json!({ "monitors": monitors })))
}

pub async fn get_screenshot_handler(
    State(state): State<AppState>,
    Query(query): Query<ScreenshotQuery>,
) -> Result<Response, VeronError> {
    state
        .control
        .ensure_screen_allowed()
        .map_err(VeronError::forbidden)?;

    let settings = state.manager.get_settings();
    let max_width = query
        .max_width
        .unwrap_or(settings.control_screenshot_max_width)
        .clamp(640, 3840);
    let quality = query
        .quality
        .unwrap_or(settings.control_screenshot_quality)
        .clamp(30, 95);
    let monitor_id = query.monitor_id.clone();
    let window_only = query.window_only.unwrap_or(false);

    let (jpeg, meta) = tokio::task::spawn_blocking(move || {
        capture_screen(monitor_id.as_deref(), window_only, max_width, quality)
    })
    .await
    .map_err(|e| VeronError::internal(format!("Screenshot task failed: {}", e)))?
    .map_err(VeronError::internal)?;

    let detail = format!(
        "{} {}x{} (src {}x{}) {}B",
        meta.monitor_id,
        meta.width,
        meta.height,
        meta.source_width,
        meta.source_height,
        jpeg.len()
    );
    state.control.record_last_capture(meta.clone());
    state.control.record_audit("screenshot", true, &detail);

    if query
        .format
        .as_deref()
        .is_some_and(|f| f.eq_ignore_ascii_case("json"))
    {
        let b64 = base64::engine::general_purpose::STANDARD.encode(&jpeg);
        return Ok(Json(serde_json::json!({
            "mime_type": "image/jpeg",
            "data_base64": b64,
            "meta": meta,
            "bytes": jpeg.len(),
        }))
        .into_response());
    }

    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if let Ok(v) = HeaderValue::from_str(&meta.width.to_string()) {
        headers.insert("x-veron-capture-width", v);
    }
    if let Ok(v) = HeaderValue::from_str(&meta.height.to_string()) {
        headers.insert("x-veron-capture-height", v);
    }
    if let Ok(v) = HeaderValue::from_str(&meta.source_width.to_string()) {
        headers.insert("x-veron-source-width", v);
    }
    if let Ok(v) = HeaderValue::from_str(&meta.source_height.to_string()) {
        headers.insert("x-veron-source-height", v);
    }
    if let Ok(v) = HeaderValue::from_str(&meta.origin_x.to_string()) {
        headers.insert("x-veron-origin-x", v);
    }
    if let Ok(v) = HeaderValue::from_str(&meta.origin_y.to_string()) {
        headers.insert("x-veron-origin-y", v);
    }
    if let Ok(v) = HeaderValue::from_str(&meta.scale_factor.to_string()) {
        headers.insert("x-veron-scale-factor", v);
    }
    if let Ok(v) = HeaderValue::from_str(&meta.monitor_id) {
        headers.insert("x-veron-monitor-id", v);
    }
    if let Some(ref title) = meta.active_window {
        let safe_title: String = title
            .chars()
            .filter(|c| c.is_ascii() && !c.is_control())
            .take(120)
            .collect();
        if !safe_title.is_empty() {
            if let Ok(v) = HeaderValue::from_str(&safe_title) {
                headers.insert("x-veron-active-window", v);
            }
        }
    }

    Ok((StatusCode::OK, headers, jpeg).into_response())
}

pub async fn get_windows_handler(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, VeronError> {
    state
        .control
        .ensure_screen_allowed()
        .map_err(VeronError::forbidden)?;
    let windows = tokio::task::spawn_blocking(list_windows)
        .await
        .map_err(|e| VeronError::internal(format!("Windows task failed: {}", e)))?
        .map_err(VeronError::internal)?;
    Ok(Json(serde_json::json!({ "windows": windows })))
}

pub async fn focus_window_handler(
    State(state): State<AppState>,
    Json(payload): Json<FocusWindowPayload>,
) -> Result<impl IntoResponse, VeronError> {
    state
        .control
        .ensure_input_allowed()
        .map_err(VeronError::forbidden)?;
    let hwnd = payload.hwnd;
    tokio::task::spawn_blocking(move || focus_window(hwnd))
        .await
        .map_err(|e| VeronError::internal(format!("Focus task failed: {}", e)))?
        .map_err(VeronError::internal)?;
    state
        .control
        .record_audit("focus_window", true, &format!("hwnd={}", hwnd));
    Ok(Json(serde_json::json!({ "ok": true, "hwnd": hwnd })))
}

pub async fn control_input_handler(
    State(state): State<AppState>,
    Json(payload): Json<InputActionPayload>,
) -> Result<impl IntoResponse, VeronError> {
    // release_all is always allowed as a safety action even when input is disabled.
    if matches!(payload, InputActionPayload::ReleaseAll) {
        tokio::task::spawn_blocking(release_all_inputs)
            .await
            .map_err(|e| VeronError::internal(format!("Release task failed: {}", e)))?;
        state.control.record_audit("release_all", true, "manual");
        return Ok(Json(serde_json::json!({ "ok": true })));
    }

    state
        .control
        .ensure_input_allowed()
        .map_err(VeronError::forbidden)?;

    let last_cap = state.control.last_capture();
    let kill_rx = state.control.subscribe_kill();

    let (action_label, detail) = match payload {
        InputActionPayload::Move { x, y, coord_space } => {
            let (px, py) = resolve_coords(x, y, &coord_space, last_cap.as_ref())
                .map_err(VeronError::bad_request)?;
            tokio::task::spawn_blocking(move || mouse_move(px, py))
                .await
                .map_err(|e| VeronError::internal(e.to_string()))?
                .map_err(VeronError::internal)?;
            ("move", format!("({},{})", px, py))
        }
        InputActionPayload::Click {
            x,
            y,
            coord_space,
            button,
            double,
        } => {
            let btn = MouseButton::parse(&button).map_err(VeronError::bad_request)?;
            let (px, py) = resolve_coords(x, y, &coord_space, last_cap.as_ref())
                .map_err(VeronError::bad_request)?;
            tokio::task::spawn_blocking(move || mouse_click(px, py, btn, double))
                .await
                .map_err(|e| VeronError::internal(e.to_string()))?
                .map_err(VeronError::internal)?;
            (
                if double { "double_click" } else { "click" },
                format!("{} ({},{})", button, px, py),
            )
        }
        InputActionPayload::Drag {
            x1,
            y1,
            x2,
            y2,
            coord_space,
            button,
            steps,
            duration_ms,
        } => {
            let btn = MouseButton::parse(&button).map_err(VeronError::bad_request)?;
            let (sx, sy) = resolve_coords(x1, y1, &coord_space, last_cap.as_ref())
                .map_err(VeronError::bad_request)?;
            let (ex, ey) = resolve_coords(x2, y2, &coord_space, last_cap.as_ref())
                .map_err(VeronError::bad_request)?;
            tokio::task::spawn_blocking(move || {
                mouse_drag(sx, sy, ex, ey, btn, steps, duration_ms, &kill_rx)
            })
            .await
            .map_err(|e| VeronError::internal(e.to_string()))?
            .map_err(VeronError::internal)?;
            ("drag", format!("({},{})->({},{})", sx, sy, ex, ey))
        }
        InputActionPayload::Scroll {
            x,
            y,
            coord_space,
            delta_x,
            delta_y,
        } => {
            let target = match (x, y) {
                (Some(xv), Some(yv)) => Some(
                    resolve_coords(xv, yv, &coord_space, last_cap.as_ref())
                        .map_err(VeronError::bad_request)?,
                ),
                _ => None,
            };
            let (px, py) = match target {
                Some((a, b)) => (Some(a), Some(b)),
                None => (None, None),
            };
            tokio::task::spawn_blocking(move || mouse_scroll(px, py, delta_x, delta_y))
                .await
                .map_err(|e| VeronError::internal(e.to_string()))?
                .map_err(VeronError::internal)?;
            ("scroll", format!("dx={} dy={}", delta_x, delta_y))
        }
        InputActionPayload::Type { text } => {
            let char_count = text.chars().count();
            if char_count > 4000 {
                return Err(VeronError::bad_request(
                    "Text length exceeds 4000 characters",
                ));
            }
            tokio::task::spawn_blocking(move || type_text(&text, &kill_rx))
                .await
                .map_err(|e| VeronError::internal(e.to_string()))?
                .map_err(VeronError::internal)?;
            // Never persist typed text (could contain passwords or secrets).
            ("type", format!("chars={}", char_count))
        }
        InputActionPayload::Key { keys, hold_ms } => {
            let summary = keys.join("+");
            let keys_clone = keys.clone();
            tokio::task::spawn_blocking(move || send_hotkey(&keys_clone, hold_ms, &kill_rx))
                .await
                .map_err(|e| VeronError::internal(e.to_string()))?
                .map_err(VeronError::internal)?;
            ("key", format!("{} hold={}ms", summary, hold_ms))
        }
        InputActionPayload::ReleaseAll => unreachable!(),
    };

    state.control.record_audit(action_label, true, &detail);
    Ok(Json(
        serde_json::json!({ "ok": true, "action": action_label, "detail": detail }),
    ))
}

pub async fn get_browser_status_handler(State(state): State<AppState>) -> impl IntoResponse {
    Json(get_browser_status(&state.control).await)
}

pub async fn start_browser_handler(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, VeronError> {
    state
        .control
        .ensure_browser_allowed()
        .map_err(VeronError::forbidden)?;
    let status = start_managed_browser(&state.control)
        .await
        .map_err(VeronError::bad_request)?;
    Ok(Json(status))
}

pub async fn stop_browser_handler(State(state): State<AppState>) -> impl IntoResponse {
    stop_managed_browser_sync(&state.control);
    state.control.record_audit("browser_stop", true, "stopped");
    Json(get_browser_status(&state.control).await)
}

/// Proxies HTTP CDP discovery endpoints (`/json/version`, `/json/list`, etc.)
/// to the managed loopback Chromium instance and rewrites WebSocket debugger URLs.
pub async fn cdp_http_proxy_handler(
    State(state): State<AppState>,
    method: Method,
    Path(subpath): Path<String>,
    uri: Uri,
) -> Result<Response, VeronError> {
    state
        .control
        .ensure_browser_allowed()
        .map_err(VeronError::forbidden)?;

    if !is_safe_cdp_subpath(&subpath) {
        return Err(VeronError::bad_request("Unsupported CDP path"));
    }

    let cdp_port = match active_browser_port(&state.control) {
        Some(p) => p,
        None => {
            if subpath.trim_start_matches('/').starts_with("json") {
                let status = start_managed_browser(&state.control)
                    .await
                    .map_err(VeronError::bad_gateway)?;
                status
                    .cdp_port
                    .ok_or_else(|| VeronError::bad_gateway("Managed browser has no CDP port"))?
            } else {
                return Err(VeronError::bad_gateway("Managed browser is not running"));
            }
        }
    };

    let clean_sub = subpath.trim_start_matches('/');
    let mut target = format!("http://127.0.0.1:{}/{}", cdp_port, clean_sub);
    if let Some(q) = uri.query() {
        target.push('?');
        target.push_str(q);
    }

    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| VeronError::internal(e.to_string()))?;

    let req = match method {
        Method::PUT => client.put(&target),
        Method::POST => client.post(&target),
        Method::DELETE => client.delete(&target),
        _ => client.get(&target),
    };

    let resp = req
        .send()
        .await
        .map_err(|e| VeronError::bad_gateway(format!("CDP request failed: {}", e)))?;
    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let content_type = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/json")
        .to_string();
    let body_text = resp
        .text()
        .await
        .map_err(|e| VeronError::bad_gateway(format!("CDP body read failed: {}", e)))?;

    let rewritten = rewrite_cdp_json(&body_text, cdp_port, state.port);
    state.control.mark_action();

    let mut out_headers = HeaderMap::new();
    if let Ok(v) = HeaderValue::from_str(&content_type) {
        out_headers.insert(header::CONTENT_TYPE, v);
    }
    out_headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok((status, out_headers, Body::from(rewritten)).into_response())
}

/// Relays WebSocket CDP traffic to the managed loopback Chromium instance and
/// immediately terminates the socket if the kill-switch fires or browser control is disabled.
pub async fn cdp_ws_proxy_handler(
    State(state): State<AppState>,
    Path(subpath): Path<String>,
    ws: WebSocketUpgrade,
) -> Result<Response, VeronError> {
    state
        .control
        .ensure_browser_allowed()
        .map_err(VeronError::forbidden)?;

    if !is_safe_cdp_subpath(&subpath) {
        return Err(VeronError::bad_request("Unsupported CDP WebSocket path"));
    }

    let cdp_port = active_browser_port(&state.control)
        .ok_or_else(|| VeronError::bad_gateway("Managed browser is not running"))?;
    let clean_sub = subpath.trim_start_matches('/');
    let upstream_url = format!("ws://127.0.0.1:{}/{}", cdp_port, clean_sub);

    state
        .control
        .record_audit("cdp_ws_open", true, &format!("path={}", clean_sub));

    Ok(ws
        .max_message_size(32 * 1024 * 1024)
        .on_upgrade(move |socket| relay_cdp_ws(socket, upstream_url, state)))
}

async fn relay_cdp_ws(client_ws: WebSocket, upstream_url: String, state: AppState) {
    let upstream = match tokio_tungstenite::connect_async(&upstream_url).await {
        Ok((ws, _)) => ws,
        Err(err) => {
            tracing::warn!(url = %upstream_url, error = %err, "Failed to connect to managed Chromium CDP WS");
            return;
        }
    };

    let mut kill_rx = state.control.subscribe_kill();
    let (mut client_tx, mut client_rx) = client_ws.split();
    let (mut up_tx, mut up_rx) = upstream.split();

    loop {
        tokio::select! {
            _ = kill_rx.changed() => {
                tracing::info!("Closing CDP WebSocket due to kill-switch");
                let _ = client_tx.send(AxumWsMsg::Close(None)).await;
                let _ = up_tx.send(TungWsMsg::Close(None)).await;
                break;
            }
            msg = client_rx.next() => {
                match msg {
                    Some(Ok(m)) => {
                        if !state.control.can_browser() {
                            let _ = client_tx.send(AxumWsMsg::Close(None)).await;
                            break;
                        }
                        state.control.mark_action();
                        let converted = match m {
                            AxumWsMsg::Text(t) => Some(TungWsMsg::Text(t.to_string().into())),
                            AxumWsMsg::Binary(b) => Some(TungWsMsg::Binary(b)),
                            AxumWsMsg::Ping(p) => Some(TungWsMsg::Ping(p)),
                            AxumWsMsg::Pong(p) => Some(TungWsMsg::Pong(p)),
                            AxumWsMsg::Close(_) => {
                                let _ = up_tx.send(TungWsMsg::Close(None)).await;
                                break;
                            }
                        };
                        if let Some(cm) = converted {
                            if up_tx.send(cm).await.is_err() {
                                break;
                            }
                        }
                    }
                    _ => break,
                }
            }
            msg = up_rx.next() => {
                match msg {
                    Some(Ok(m)) => {
                        let converted = match m {
                            TungWsMsg::Text(t) => Some(AxumWsMsg::Text(t.to_string().into())),
                            TungWsMsg::Binary(b) => Some(AxumWsMsg::Binary(b)),
                            TungWsMsg::Ping(p) => Some(AxumWsMsg::Ping(p)),
                            TungWsMsg::Pong(p) => Some(AxumWsMsg::Pong(p)),
                            TungWsMsg::Close(_) => {
                                let _ = client_tx.send(AxumWsMsg::Close(None)).await;
                                break;
                            }
                            TungWsMsg::Frame(_) => None,
                        };
                        if let Some(cm) = converted {
                            if client_tx.send(cm).await.is_err() {
                                break;
                            }
                        }
                    }
                    _ => break,
                }
            }
        }
    }
}

fn find_server(state: &AppState, id: &str) -> Result<RemoteServer, VeronError> {
    state
        .manager
        .get_server(id)
        .ok_or_else(|| VeronError::not_found(format!("Server '{}' not found", id)))
}

pub async fn get_server_control_status_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, VeronError> {
    let server = find_server(&state, &id)?;
    let pw_ver = PLAYWRIGHT_MCP_VERSION.to_string();
    let srv_id = server.id.clone();

    let script = format!(
        r#"
import json, os, shutil, subprocess
pw_ver = __import__('base64').b64decode({pw_ver}).decode('utf-8')
home = os.path.expanduser('~')
bridge_candidates = [os.path.join(home, '.local', 'bin', 'veron-bridge'), shutil.which('veron-bridge') or '']
bridge_path = next((p for p in bridge_candidates if p and os.path.isfile(p) and os.access(p, os.X_OK)), None)
bridge_supports_mcp = False
if bridge_path:
    try:
        out = subprocess.run([bridge_path, '--help'], capture_output=True, text=True, timeout=5)
        combined = (out.stdout or '') + '\n' + (out.stderr or '')
        bridge_supports_mcp = 'mcp' in combined and 'playwright-mcp' in combined
    except Exception:
        pass
node_path = shutil.which('node')
npm_path = shutil.which('npm')
pw_bin = os.path.join(home, '.local', 'share', 'veron-bridge', 'playwright-mcp', 'node_modules', '.bin', 'playwright-mcp')
pw_installed = os.path.isfile(pw_bin)
cfg_path = os.path.join(home, '.gemini', 'config', 'mcp_config.json')
cfg_exists = os.path.isfile(cfg_path)
cfg_error = None
veron_pc = False
veron_browser = False
if cfg_exists:
    try:
        raw = open(cfg_path, 'r', encoding='utf-8').read().strip()
        data = json.loads(raw) if raw else {{}}
        if isinstance(data, dict):
            servers = data.get('mcpServers') or {{}}
            if isinstance(servers, dict):
                veron_pc = 'veron-pc' in servers
                veron_browser = 'veron-browser' in servers
    except Exception as e:
        cfg_error = str(e)
gemini_md_path = os.path.join(home, '.gemini', 'config', 'GEMINI.md')
gemini_md_configured = False
if os.path.isfile(gemini_md_path):
    try:
        md_raw = open(gemini_md_path, 'r', encoding='utf-8').read()
        gemini_md_configured = '<!-- veron:mcp:begin -->' in md_raw
    except Exception:
        pass
print(json.dumps({{
    'server_id': __import__('base64').b64decode({srv_id}).decode('utf-8'),
    'bridge_installed': bridge_path is not None,
    'bridge_path': bridge_path,
    'bridge_supports_mcp': bridge_supports_mcp,
    'node_available': node_path is not None,
    'npm_available': npm_path is not None,
    'playwright_installed': pw_installed,
    'playwright_version': pw_ver,
    'mcp_config_path': cfg_path,
    'mcp_config_exists': cfg_exists,
    'mcp_config_error': cfg_error,
    'veron_pc_configured': veron_pc,
    'veron_browser_configured': veron_browser,
    'gemini_md_configured': gemini_md_configured,
}}))
"#,
        pw_ver = b64_literal(&pw_ver),
        srv_id = b64_literal(&srv_id),
    );

    let out = tokio::task::spawn_blocking(move || run_remote_python(&server, &script, None))
        .await
        .map_err(|e| VeronError::internal(e.to_string()))?
        .map_err(VeronError::bad_gateway)?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(VeronError::bad_gateway(format!(
            "Failed to inspect remote agent MCP config: {}",
            stderr.trim()
        )));
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
    let parsed: RemoteControlStatusResponse = serde_json::from_str(stdout.trim())
        .map_err(|e| VeronError::bad_gateway(format!("Invalid remote status JSON: {}", e)))?;
    Ok(Json(parsed))
}

pub async fn provision_server_control_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<ProvisionControlPayload>,
) -> Result<impl IntoResponse, VeronError> {
    let server = find_server(&state, &id)?;
    let server_for_docs = server.clone();
    let enable_pc = if payload.enable_pc { "1" } else { "0" };
    let enable_browser = if payload.enable_browser { "1" } else { "0" };
    let install_pw = if payload.install_playwright { "1" } else { "0" };
    let remove = if payload.remove { "1" } else { "0" };

    let script = format!(
        r#"
import base64, json, os, shutil, subprocess, tempfile
enable_pc = base64.b64decode({enable_pc}).decode('utf-8') == '1'
enable_browser = base64.b64decode({enable_browser}).decode('utf-8') == '1'
install_pw = base64.b64decode({install_pw}).decode('utf-8') == '1'
remove = base64.b64decode({remove}).decode('utf-8') == '1'
pw_ver = base64.b64decode({pw_ver}).decode('utf-8')

home = os.path.expanduser('~')
bridge_candidates = [os.path.join(home, '.local', 'bin', 'veron-bridge'), shutil.which('veron-bridge') or '']
bridge_path = next((p for p in bridge_candidates if p and os.path.isfile(p) and os.access(p, os.X_OK)), None)
if not remove and not bridge_path:
    print(json.dumps({{'success': False, 'error': 'veron-bridge is not installed on this server. Install or update it in Telegram & Bridge settings first.'}}))
    raise SystemExit(0)

pw_prefix = os.path.join(home, '.local', 'share', 'veron-bridge', 'playwright-mcp')
pw_bin = os.path.join(pw_prefix, 'node_modules', '.bin', 'playwright-mcp')
pw_installed = os.path.isfile(pw_bin)
pw_msg = None

if not remove and enable_browser and install_pw and not pw_installed:
    npm_path = shutil.which('npm')
    if not npm_path:
        pw_msg = 'npm not found on server; install Node.js 20+ or disable browser MCP.'
    else:
        os.makedirs(pw_prefix, exist_ok=True)
        res = subprocess.run(
            [npm_path, 'install', '--prefix', pw_prefix, '--no-audit', '--no-fund', '--silent', f'@playwright/mcp@{{pw_ver}}'],
            capture_output=True, text=True, timeout=180
        )
        pw_installed = os.path.isfile(pw_bin)
        if res.returncode == 0 and pw_installed:
            pw_msg = f'Installed @playwright/mcp@{{pw_ver}}'
        else:
            pw_msg = ((res.stderr or res.stdout or 'npm install failed').strip())[:240]

cfg_dir = os.path.join(home, '.gemini', 'config')
cfg_path = os.path.join(cfg_dir, 'mcp_config.json')
os.makedirs(cfg_dir, exist_ok=True)

data = {{}}
backup_path = None
if os.path.isfile(cfg_path):
    raw = open(cfg_path, 'r', encoding='utf-8').read()
    stripped = raw.strip()
    if stripped:
        try:
            parsed = json.loads(stripped)
            if not isinstance(parsed, dict):
                print(json.dumps({{'success': False, 'error': 'mcp_config.json root must be a JSON object'}}))
                raise SystemExit(0)
            data = parsed
        except Exception as e:
            print(json.dumps({{'success': False, 'error': f'Failed to parse existing mcp_config.json: {{e}}'}}))
            raise SystemExit(0)
        backup_path = cfg_path + '.bak'
        shutil.copy2(cfg_path, backup_path)

servers = data.get('mcpServers')
if not isinstance(servers, dict):
    servers = {{}}
data['mcpServers'] = servers

if remove:
    servers.pop('veron-pc', None)
    servers.pop('veron-browser', None)
else:
    if enable_pc:
        servers['veron-pc'] = {{
            'command': bridge_path,
            'args': ['mcp'],
        }}
    else:
        servers.pop('veron-pc', None)
    if enable_browser:
        servers['veron-browser'] = {{
            'command': bridge_path,
            'args': ['playwright-mcp'],
        }}
    else:
        servers.pop('veron-browser', None)

fd, tmp_path = tempfile.mkstemp(prefix='.mcp_config.', dir=cfg_dir)
try:
    with os.fdopen(fd, 'w', encoding='utf-8') as f:
        json.dump(data, f, indent=2)
        f.write('\n')
    os.chmod(tmp_path, 0o600)
    os.replace(tmp_path, cfg_path)
except Exception:
    try:
        os.unlink(tmp_path)
    except Exception:
        pass
    raise

msg = 'Removed Veron MCP entries from mcp_config.json' if remove else 'Updated mcp_config.json. Start a new agent session to load MCP tools.'
print(json.dumps({{
    'success': True,
    'mcp_config_path': cfg_path,
    'veron_pc_configured': 'veron-pc' in servers,
    'veron_browser_configured': 'veron-browser' in servers,
    'playwright_installed': pw_installed,
    'playwright_message': pw_msg,
    'backup_path': backup_path,
    'message': msg,
}}))
"#,
        enable_pc = b64_literal(enable_pc),
        enable_browser = b64_literal(enable_browser),
        install_pw = b64_literal(install_pw),
        remove = b64_literal(remove),
        pw_ver = b64_literal(PLAYWRIGHT_MCP_VERSION),
    );

    let out = tokio::task::spawn_blocking(move || run_remote_python(&server, &script, None))
        .await
        .map_err(|e| VeronError::internal(e.to_string()))?
        .map_err(VeronError::bad_gateway)?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(VeronError::bad_gateway(format!(
            "SSH provisioning failed: {}",
            stderr.trim()
        )));
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
    let val: serde_json::Value = serde_json::from_str(stdout.trim()).map_err(|e| {
        VeronError::bad_gateway(format!("Invalid remote provision response: {}", e))
    })?;
    if val.get("success").and_then(|v| v.as_bool()) != Some(true) {
        let err = val
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Provisioning failed");
        return Err(VeronError::bad_request(err));
    }

    let mut resp: ProvisionControlResponse = serde_json::from_value(val)
        .map_err(|e| VeronError::bad_gateway(format!("Malformed provision JSON: {}", e)))?;

    if payload.install_agent_instructions || payload.remove {
        let block =
            if payload.remove || (!resp.veron_pc_configured && !resp.veron_browser_configured) {
                None
            } else {
                Some(mcp_instructions_block(
                    resp.veron_pc_configured,
                    resp.veron_browser_configured,
                ))
            };
        match tokio::task::spawn_blocking(move || {
            sync_remote_gemini_md_block(&server_for_docs, "mcp", block.as_deref())
        })
        .await
        {
            Ok(Ok(path)) => resp.agent_instructions_path = Some(path),
            Ok(Err(err)) => {
                tracing::warn!(server = %id, error = %err, "Failed to update remote GEMINI.md MCP block");
            }
            Err(err) => {
                tracing::warn!(server = %id, error = %err, "GEMINI.md sync task failed");
            }
        }
    }

    state.control.record_audit(
        "mcp_provision",
        true,
        &format!("server={} remove={}", id, payload.remove),
    );
    Ok(Json(resp))
}
