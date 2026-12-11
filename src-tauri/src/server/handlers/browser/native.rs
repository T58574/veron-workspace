use crate::server::{AppState, VeronError};
use axum::{extract::State, http::StatusCode, Json};
use serde::Deserialize;

use super::tunnel::ensure_socks_tunnel;

#[derive(Debug, Deserialize)]
pub struct ShowNativeBrowserPayload {
    pub url: String,
    pub server_id: Option<String>,
    /// A SOCKS5 proxy of the user, when the traffic does not go through a
    /// tunnel of Veron.
    #[serde(default)]
    pub proxy_port: Option<u16>,
    pub bounds: crate::browser::RectDto,
}

#[derive(Debug, Deserialize)]
pub struct BoundsNativeBrowserPayload {
    pub bounds: crate::browser::RectDto,
}

#[derive(Debug, Deserialize)]
pub struct NavigateNativeBrowserPayload {
    pub url: String,
    pub server_id: Option<String>,
    #[serde(default)]
    pub proxy_port: Option<u16>,
}

#[derive(Debug, Deserialize)]
pub struct ActionNativeBrowserPayload {
    pub action: crate::browser::BrowserAction,
    /// The payload of the action, when it takes one (the zoom factor).
    #[serde(default)]
    pub value: Option<f64>,
}

/// The port the traffic of the browser goes through.
///
/// An explicit proxy port is the proxy of the user: the traffic only has to
/// be pointed at it. Otherwise the tunnel of the server carries the traffic,
/// and without a server the traffic is direct.
async fn resolve_proxy_port(
    state: &AppState,
    server_id: Option<&str>,
    proxy_port: Option<u16>,
) -> Result<Option<u16>, VeronError> {
    if let Some(port) = proxy_port {
        return Ok(Some(port));
    }

    let Some(sid) = server_id else {
        return Ok(None);
    };

    let Some(srv) = state.manager.get_server(sid) else {
        return Ok(None);
    };

    match ensure_socks_tunnel(srv).await {
        Ok(port) => Ok(Some(port)),
        Err(err) => Err(VeronError::bad_gateway(format!(
            "Failed to establish SOCKS5 tunnel: {}",
            err
        ))),
    }
}

pub async fn show_native_browser_handler(
    State(state): State<AppState>,
    Json(payload): Json<ShowNativeBrowserPayload>,
) -> Result<Json<serde_json::Value>, VeronError> {
    let Some(ref proxy) = state.browser_proxy else {
        return Err(VeronError::bad_request(
            "Native browser is not available in headless/server-only mode",
        ));
    };

    if !crate::browser::is_allowed_browser_url(&payload.url) {
        return Err(VeronError::bad_request(
            "Only http:// and https:// URLs are allowed in the embedded browser",
        ));
    }

    let proxy_port =
        resolve_proxy_port(&state, payload.server_id.as_deref(), payload.proxy_port).await?;

    let _ = proxy.send_event(crate::browser::BrowserEvent::Show {
        url: payload.url,
        bounds: payload.bounds,
        server_id: payload.server_id,
        proxy_port,
    });

    Ok(Json(serde_json::json!({ "success": true })))
}

pub async fn hide_native_browser_handler(State(state): State<AppState>) -> Json<serde_json::Value> {
    if let Some(ref proxy) = state.browser_proxy {
        let _ = proxy.send_event(crate::browser::BrowserEvent::Hide);
    }
    Json(serde_json::json!({ "success": true }))
}

pub async fn bounds_native_browser_handler(
    State(state): State<AppState>,
    Json(payload): Json<BoundsNativeBrowserPayload>,
) -> Json<serde_json::Value> {
    if let Some(ref proxy) = state.browser_proxy {
        let _ = proxy.send_event(crate::browser::BrowserEvent::SetBounds {
            bounds: payload.bounds,
        });
    }
    Json(serde_json::json!({ "success": true }))
}

pub async fn navigate_native_browser_handler(
    State(state): State<AppState>,
    Json(payload): Json<NavigateNativeBrowserPayload>,
) -> Result<Json<serde_json::Value>, VeronError> {
    let Some(ref proxy) = state.browser_proxy else {
        return Err(VeronError::bad_request(
            "Native browser is not available in headless/server-only mode",
        ));
    };

    if !crate::browser::is_allowed_browser_url(&payload.url) {
        return Err(VeronError::bad_request(
            "Only http:// and https:// URLs are allowed in the embedded browser",
        ));
    }

    let proxy_port =
        resolve_proxy_port(&state, payload.server_id.as_deref(), payload.proxy_port).await?;

    let _ = proxy.send_event(crate::browser::BrowserEvent::Navigate {
        url: payload.url,
        server_id: payload.server_id,
        proxy_port,
    });

    Ok(Json(serde_json::json!({ "success": true })))
}

pub async fn action_native_browser_handler(
    State(state): State<AppState>,
    Json(payload): Json<ActionNativeBrowserPayload>,
) -> Json<serde_json::Value> {
    if let Some(ref proxy) = state.browser_proxy {
        let _ = proxy.send_event(crate::browser::BrowserEvent::Action {
            action: payload.action,
            value: payload.value,
        });
    }
    Json(serde_json::json!({ "success": true }))
}

/// Opens the folder the built-in browser writes its downloads to.
pub async fn open_downloads_folder_handler(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    state
        .manager
        .open_downloads_in_explorer()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(serde_json::json!({ "opened": true })))
}

pub async fn state_native_browser_handler(
    State(state): State<AppState>,
) -> Json<crate::browser::BrowserState> {
    let current = state.browser_state.read().clone();
    Json(current)
}
