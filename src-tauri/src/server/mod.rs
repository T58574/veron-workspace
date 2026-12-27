pub mod error;
pub mod handlers;
pub mod network;

pub use error::VeronError;

/// Default HTTP/WebSocket server port used by the CLI, the API client and the
/// reverse-tunnel mapping when no explicit port is configured.
pub const DEFAULT_PORT: u16 = 4567;

#[cfg(test)]
mod tests;

pub use network::get_network_interfaces;

use crate::browser::{BrowserEvent, BrowserState};
use crate::session::SessionManager;
use axum::{
    body::Bytes,
    extract::{ConnectInfo, DefaultBodyLimit, Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{any, delete, get, post},
    Json, Router,
};
use parking_lot::RwLock;
use rust_embed::RustEmbed;
use std::sync::Arc;
use tao::event_loop::EventLoopProxy;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};

#[derive(RustEmbed)]
#[folder = "../dist"]
struct FrontendAssets;

#[derive(Clone)]
pub struct AppState {
    pub manager: Arc<SessionManager>,
    pub port: u16,
    pub auth_token: Arc<String>,
    pub browser_proxy: Option<EventLoopProxy<BrowserEvent>>,
    pub browser_state: Arc<RwLock<BrowserState>>,
    pub lan_enabled: Arc<std::sync::atomic::AtomicBool>,
    /// Address the HTTP server is initially bound to.
    pub bind_addr: std::net::IpAddr,
    /// Shutdown handle for dynamically spawned LAN listeners (when started on loopback).
    pub lan_shutdown: Arc<parking_lot::Mutex<Option<tokio::sync::watch::Sender<bool>>>>,
    pub tunnel_supervisor: Arc<crate::reverse_tunnel::ReverseTunnelSupervisor>,
    pub control: Arc<crate::control::ControlManager>,
    pub updater: Arc<crate::updater::UpdaterManager>,
    pub daemon_mode: bool,
    pub shutdown_tx: Arc<tokio::sync::watch::Sender<bool>>,
    /// Broadcast channel relaying BrowserEvents from a detached daemon to an attached GUI shell.
    pub gui_bridge_tx: tokio::sync::broadcast::Sender<BrowserEvent>,
    /// Number of currently connected desktop GUI bridge streams.
    pub gui_bridge_clients: Arc<std::sync::atomic::AtomicUsize>,
}

impl AppState {
    /// True when the server can be shared over LAN (either bound to a non-loopback
    /// address at startup, or capable of dynamically binding LAN interfaces on demand).
    pub fn is_lan_capable(&self) -> bool {
        true
    }

    /// True when either an in-process GUI or a detached GUI bridge client is attached.
    pub fn has_gui(&self) -> bool {
        self.browser_proxy.is_some()
            || self
                .gui_bridge_clients
                .load(std::sync::atomic::Ordering::Relaxed)
                > 0
    }

    /// Dispatches a `BrowserEvent` to either the in-process event loop or the attached GUI bridge.
    pub fn send_browser_event(&self, event: BrowserEvent) -> bool {
        if let Some(ref proxy) = self.browser_proxy {
            let _ = proxy.send_event(event);
            return true;
        }
        if self
            .gui_bridge_clients
            .load(std::sync::atomic::Ordering::Relaxed)
            > 0
        {
            let _ = self.gui_bridge_tx.send(event);
            return true;
        }
        false
    }

    #[cfg(test)]
    pub fn for_test(manager: Arc<SessionManager>) -> Self {
        Self::for_test_with_token(manager, "")
    }

    /// A test state that actually enforces the auth token.
    ///
    /// `for_test` leaves the token empty, which disables the auth
    /// middleware — so the middleware itself would otherwise never run in a
    /// test.
    #[cfg(test)]
    pub fn for_test_with_token(manager: Arc<SessionManager>, token: &str) -> Self {
        let updates_dir = manager.paths().updates_dir();
        let control = crate::control::ControlManager::new(manager.clone());
        let (shutdown_tx, _) = tokio::sync::watch::channel(false);
        let (gui_bridge_tx, _) = tokio::sync::broadcast::channel(64);
        Self {
            manager,
            port: DEFAULT_PORT,
            auth_token: Arc::new(token.to_string()),
            browser_proxy: None,
            browser_state: Arc::new(RwLock::new(BrowserState::default())),
            lan_enabled: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            bind_addr: std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
            lan_shutdown: Arc::new(parking_lot::Mutex::new(None)),
            tunnel_supervisor: crate::reverse_tunnel::ReverseTunnelSupervisor::new(),
            control,
            updater: Arc::new(crate::updater::UpdaterManager::new(updates_dir)),
            daemon_mode: false,
            shutdown_tx: Arc::new(shutdown_tx),
            gui_bridge_tx,
            gui_bridge_clients: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        }
    }
}

#[cfg(test)]
pub fn is_allowed_origin(origin: &HeaderValue) -> bool {
    is_allowed_origin_with_lan(origin, false)
}

pub fn is_allowed_origin_with_lan(origin: &HeaderValue, lan_enabled: bool) -> bool {
    let Ok(val) = origin.to_str() else {
        return false;
    };
    if val.starts_with("tauri://") || val.starts_with("vscode-webview://") {
        return true;
    }
    if let Ok(parsed) = reqwest::Url::parse(val) {
        if let Some(host) = parsed.host_str() {
            if host == "localhost" || host == "127.0.0.1" || host == "[::1]" {
                return true;
            }
            if let Ok(ip) = host.parse::<std::net::IpAddr>() {
                return match ip {
                    std::net::IpAddr::V4(v4) => {
                        v4.is_loopback() || (lan_enabled && (v4.is_private() || v4.is_link_local()))
                    }
                    std::net::IpAddr::V6(v6) => v6.is_loopback(),
                };
            }
        }
    }
    false
}

/// Compares a candidate token against the expected one in constant time.
///
/// A plain string comparison returns as soon as it finds a difference, so
/// the response time tells an attacker how many leading bytes were right.
/// The token grants full terminal and filesystem access, so it is compared
/// byte by byte instead.
fn tokens_match(candidate: &str, expected: &str) -> bool {
    let candidate = candidate.as_bytes();
    let expected = expected.as_bytes();
    if candidate.len() != expected.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in candidate.iter().zip(expected.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

async fn auth_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Result<Response, Response> {
    // 0. On-demand LAN access control: block non-loopback connections if LAN sharing is disabled
    if !state.lan_enabled.load(std::sync::atomic::Ordering::Relaxed) {
        if let Some(ci) = req
            .extensions()
            .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        {
            if !ci.0.ip().is_loopback() {
                return Err((
                    StatusCode::FORBIDDEN,
                    Json(serde_json::json!({
                        "error": "Forbidden: LAN access is currently disabled. Enable Phone Remote sharing in Veron."
                    })),
                )
                    .into_response());
            }
        }
    }

    if state.auth_token.is_empty() {
        return Ok(next.run(req).await);
    }

    let path = req.uri().path();
    // Static files and SPA fallback are public
    if !path.starts_with("/api/") && !path.starts_with("/ws/") {
        return Ok(next.run(req).await);
    }

    // 1. Authorization: Bearer <token>
    if let Some(auth_hdr) = req.headers().get(header::AUTHORIZATION) {
        if let Ok(auth_str) = auth_hdr.to_str() {
            let token = auth_str.strip_prefix("Bearer ").unwrap_or(auth_str).trim();
            if tokens_match(token, state.auth_token.as_str()) {
                return Ok(next.run(req).await);
            }
        }
    }

    // 2. x-veron-token header
    if let Some(tok_hdr) = req.headers().get("x-veron-token") {
        if let Ok(tok_str) = tok_hdr.to_str() {
            if tokens_match(tok_str.trim(), state.auth_token.as_str()) {
                return Ok(next.run(req).await);
            }
        }
    }

    // 3. Query parameter ?token=<token> (constant-time check)
    if let Some(query) = req.uri().query() {
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if k == "token" && tokens_match(v, state.auth_token.as_str()) {
                    return Ok(next.run(req).await);
                }
            }
        }
    }

    Err((
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({
            "error": "Unauthorized: invalid or missing Veron authentication token"
        })),
    )
        .into_response())
}

/// Decides whether a peer may talk to the server.
///
/// Loopback peers are always allowed; peers from the network only while LAN
/// sharing is switched on.
pub fn is_lan_access_allowed(lan_enabled: bool, peer_ip: std::net::IpAddr) -> bool {
    lan_enabled || peer_ip.is_loopback()
}

/// Blocks requests coming from a non-loopback peer while LAN sharing is off.
///
/// The listening socket cannot be re-bound at runtime, so the on-demand
/// "Wi-Fi sharing" switch is enforced here, at the request level. Without this
/// guard the UI would report "Sharing Disabled" while the port is still open
/// to the whole network.
///
/// The peer address comes from `ConnectInfo`, so the router has to be served
/// through `into_make_service_with_connect_info::<SocketAddr>()`.
async fn lan_guard(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<std::net::SocketAddr>,
    req: Request,
    next: Next,
) -> Response {
    let lan_enabled = state.lan_enabled.load(std::sync::atomic::Ordering::Relaxed);
    if !is_lan_access_allowed(lan_enabled, peer.ip()) {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "error": "LAN sharing is disabled. Enable it from the Remote Control dialog."
            })),
        )
            .into_response();
    }
    next.run(req).await
}

async fn disabled_browser_proxy_handler() -> impl IntoResponse {
    (
        StatusCode::GONE,
        Json(serde_json::json!({
            "error": "Browser proxy is disabled for security (same-origin isolation). Use the native WebView browser instead."
        })),
    )
}

pub fn create_router(state: AppState) -> Router {
    let cors_lan_enabled = state.lan_enabled.clone();
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(move |origin, _| {
            is_allowed_origin_with_lan(
                origin,
                cors_lan_enabled.load(std::sync::atomic::Ordering::Relaxed),
            )
        }))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::PATCH,
            Method::OPTIONS,
        ])
        .allow_headers(Any);

    Router::new()
        // System & settings routes
        .route("/api/system", get(handlers::system::get_system_info))
        .route(
            "/api/system/show",
            post(handlers::system::show_window_handler),
        )
        .route(
            "/api/system/logs/open",
            post(handlers::system::open_logs_folder_handler),
        )
        .route(
            "/api/system/shutdown",
            post(handlers::system::shutdown_server_handler),
        )
        .route(
            "/api/system/heartbeat",
            post(handlers::system::heartbeat_handler),
        )
        // Detached GUI bridge routes (Daemon <-> Desktop GUI shell)
        .route(
            "/api/gui-bridge/events",
            get(handlers::system::gui_bridge_events_handler),
        )
        .route(
            "/api/gui-bridge/state",
            post(handlers::system::gui_bridge_state_handler),
        )
        // Auto-updater routes
        .route(
            "/api/updater/status",
            get(handlers::updater::get_updater_status),
        )
        .route(
            "/api/updater/check",
            post(handlers::updater::check_updates_handler),
        )
        .route(
            "/api/updater/download",
            post(handlers::updater::download_update_handler),
        )
        .route(
            "/api/updater/apply",
            post(handlers::updater::apply_update_handler),
        )
        .route(
            "/api/settings",
            get(handlers::system::get_settings_handler)
                .post(handlers::system::update_settings_handler),
        )
        .route(
            "/api/active",
            get(handlers::system::get_active_state).post(handlers::system::set_active_state),
        )
        // Session routes
        .route(
            "/api/sessions",
            get(handlers::sessions::list_sessions).post(handlers::sessions::create_session),
        )
        .route(
            "/api/sessions/{id}",
            delete(handlers::sessions::close_session).patch(handlers::sessions::rename_session),
        )
        .route(
            "/api/sessions/{id}/resize",
            post(handlers::sessions::resize_session),
        )
        .route(
            "/api/sessions/{id}/input",
            post(handlers::sessions::send_session_input),
        )
        .route(
            "/api/sessions/{id}/reconnect",
            post(handlers::sessions::reconnect_session),
        )
        .route(
            "/api/sessions/{id}/export",
            get(handlers::sessions::export_session_history),
        )
        .route(
            "/api/sessions/{id}/dismiss-restored",
            post(handlers::sessions::dismiss_restored_command),
        )
        // Capture & screenshot upload routes
        .route(
            "/api/upload",
            post(handlers::captures::upload_screenshot)
                .layer(DefaultBodyLimit::max(50 * 1024 * 1024)),
        )
        .route(
            "/api/upload/batch",
            post(handlers::captures::upload_batch_screenshots)
                .layer(DefaultBodyLimit::max(100 * 1024 * 1024)),
        )
        .route(
            "/api/captures",
            get(handlers::captures::get_captures_info).delete(handlers::captures::clear_captures),
        )
        .route(
            "/api/captures/cleanup",
            post(handlers::captures::cleanup_captures_handler),
        )
        .route(
            "/api/captures/stats",
            get(handlers::captures::get_capture_stats_handler),
        )
        .route(
            "/api/captures/prune-ttl",
            post(handlers::captures::prune_remote_captures_handler),
        )
        .route(
            "/api/captures/open",
            post(handlers::captures::open_captures_folder),
        )
        .route(
            "/api/captures/list",
            get(handlers::captures::list_captures_handler),
        )
        .route(
            "/api/captures/file/{filename}",
            get(handlers::captures::serve_capture_file_handler)
                .delete(handlers::captures::delete_capture_file_handler),
        )
        // Workspace routes
        .route(
            "/api/workspaces",
            get(handlers::workspaces::list_workspaces).post(handlers::workspaces::create_workspace),
        )
        .route(
            "/api/workspaces/{id}",
            delete(handlers::workspaces::delete_workspace)
                .patch(handlers::workspaces::rename_workspace),
        )
        // Workspace file transfer & archive routes
        .route(
            "/api/workspaces/{id}/files",
            get(handlers::files::list_workspace_files),
        )
        .route(
            "/api/workspaces/{id}/files/upload",
            post(handlers::files::upload_workspace_file)
                .layer(DefaultBodyLimit::max(1024 * 1024 * 1024)),
        )
        .route(
            "/api/workspaces/{id}/files/download",
            get(handlers::files::download_workspace_archive),
        )
        .route(
            "/api/workspaces/{id}/files/mkdir",
            post(handlers::files::create_workspace_folder),
        )
        .route(
            "/api/workspaces/{id}/files/delete",
            delete(handlers::files::delete_workspace_file),
        )
        // Direct Server Filesystem routes (Linux VPS file manager)
        .route("/api/fs/list", get(handlers::files::fs_list_handler))
        .route(
            "/api/fs/upload",
            post(handlers::files::fs_upload_handler)
                .layer(DefaultBodyLimit::max(1024 * 1024 * 1024)),
        )
        .route(
            "/api/fs/download",
            get(handlers::files::fs_download_handler),
        )
        .route("/api/fs/mkdir", post(handlers::files::fs_mkdir_handler))
        .route("/api/fs/delete", delete(handlers::files::fs_delete_handler))
        // Developer tools routes
        .route(
            "/api/ports",
            get(handlers::tools::get_listening_ports_handler),
        )
        .route("/api/open-url", post(handlers::tools::open_url_handler))
        .route("/api/exec", post(handlers::tools::exec_command_handler))
        .route(
            "/api/clipboard",
            get(handlers::tools::get_clipboard_handler)
                .post(handlers::tools::set_clipboard_handler),
        )
        .route(
            "/api/clipboard/image",
            get(handlers::tools::get_clipboard_image_handler),
        )
        // Remote server routes
        .route(
            "/api/servers",
            get(handlers::servers::get_servers_handler)
                .post(handlers::servers::save_server_handler),
        )
        .route(
            "/api/servers/{id}",
            delete(handlers::servers::delete_server_handler),
        )
        .route(
            "/api/servers/{id}/connect",
            post(handlers::servers::connect_server_handler),
        )
        .route(
            "/api/servers/{id}/setup-key",
            post(handlers::servers::setup_server_key_handler),
        )
        .route(
            "/api/servers/{id}/sync-captures",
            post(handlers::servers::sync_server_captures_handler),
        )
        .route(
            "/api/servers/{id}/clear-captures",
            post(handlers::servers::clear_server_captures_handler),
        )
        .route(
            "/api/servers/ssh-key",
            get(handlers::servers::get_ssh_public_key_handler),
        )
        .route(
            "/api/servers/{id}/bridge/status",
            get(handlers::bridge::get_server_bridge_status_handler),
        )
        .route(
            "/api/servers/{id}/bridge/install",
            post(handlers::bridge::install_server_bridge_handler),
        )
        .route(
            "/api/servers/{id}/bridge/restart",
            post(handlers::bridge::restart_server_bridge_handler),
        )
        .route(
            "/api/servers/{id}/bridge/logs",
            get(handlers::bridge::get_server_bridge_logs_handler),
        )
        // Named configs & built-in editor routes
        .route(
            "/api/configs",
            get(handlers::configs::get_configs_handler)
                .post(handlers::configs::save_config_handler),
        )
        .route(
            "/api/configs/{id}",
            delete(handlers::configs::delete_config_handler),
        )
        .route(
            "/api/configs/{id}/content",
            get(handlers::configs::get_config_content_handler)
                .put(handlers::configs::save_config_content_handler)
                .layer(DefaultBodyLimit::max(4 * 1024 * 1024)),
        )
        .route(
            "/api/configs/{id}/restart",
            post(handlers::configs::restart_config_service_handler),
        )
        // LAN on-demand controls
        .route("/api/lan", get(handlers::system::get_lan_handler))
        .route(
            "/api/lan/toggle",
            post(handlers::system::toggle_lan_handler),
        )
        // Reverse SSH tunnel on-demand controls
        .route(
            "/api/reverse-tunnel",
            get(handlers::system::get_reverse_tunnel_handler),
        )
        .route(
            "/api/reverse-tunnel/toggle",
            post(handlers::system::toggle_reverse_tunnel_handler),
        )
        // Native child WebView2 routes
        .route(
            "/api/browser/native/show",
            post(handlers::browser::show_native_browser_handler),
        )
        .route(
            "/api/browser/native/hide",
            post(handlers::browser::hide_native_browser_handler),
        )
        .route(
            "/api/browser/native/bounds",
            post(handlers::browser::bounds_native_browser_handler),
        )
        .route(
            "/api/browser/native/navigate",
            post(handlers::browser::navigate_native_browser_handler),
        )
        .route(
            "/api/browser/native/action",
            post(handlers::browser::action_native_browser_handler),
        )
        .route(
            "/api/browser/native/state",
            get(handlers::browser::state_native_browser_handler),
        )
        .route(
            "/api/browser/downloads/open",
            post(handlers::browser::open_downloads_folder_handler),
        )
        // Companion Browser launcher and side panel proxy routes
        .route(
            "/api/browser/open",
            post(handlers::browser::open_browser_handler),
        )
        .route("/api/browser/proxy", any(disabled_browser_proxy_handler))
        // Antigravity CLI (agy 1.6.0+) live theme sync & cached telemetry/quota
        .route(
            "/api/agy/theme/sync",
            post(handlers::agy::sync_agy_theme_handler),
        )
        .route(
            "/api/agy/usage",
            get(handlers::agy::fetch_agy_usage_handler),
        )
        .route(
            "/api/agy/telemetry",
            get(handlers::agy::fetch_agy_telemetry_handler),
        )
        // Agent PC Control & managed Chromium CDP routes
        .route(
            "/api/control/status",
            get(handlers::control::get_control_status_handler),
        )
        .route(
            "/api/control/settings",
            post(handlers::control::update_control_settings_handler),
        )
        .route(
            "/api/control/panic",
            post(handlers::control::panic_control_handler),
        )
        .route(
            "/api/control/audit",
            get(handlers::control::get_control_audit_handler)
                .delete(handlers::control::clear_control_audit_handler),
        )
        .route(
            "/api/control/monitors",
            get(handlers::control::get_monitors_handler),
        )
        .route(
            "/api/control/screenshot",
            get(handlers::control::get_screenshot_handler),
        )
        .route(
            "/api/control/windows",
            get(handlers::control::get_windows_handler),
        )
        .route(
            "/api/control/windows/focus",
            post(handlers::control::focus_window_handler),
        )
        .route(
            "/api/control/windows/op",
            post(handlers::control_vision::window_op_handler),
        )
        .route(
            "/api/control/launch",
            post(handlers::control_vision::launch_app_handler),
        )
        .route(
            "/api/control/ui-tree",
            post(handlers::control_vision::ui_tree_handler),
        )
        .route(
            "/api/control/ui-click",
            post(handlers::control_vision::ui_click_handler),
        )
        .route(
            "/api/control/ui-set",
            post(handlers::control_vision::ui_set_handler),
        )
        .route(
            "/api/control/ocr",
            post(handlers::control_vision::ocr_handler),
        )
        .route(
            "/api/control/ocr-click",
            post(handlers::control_vision::ocr_click_handler),
        )
        .route(
            "/api/control/sense",
            post(handlers::control_vision::sense_handler),
        )
        .route(
            "/api/control/click-mark",
            post(handlers::control_vision::click_mark_handler),
        )
        .route(
            "/api/control/find-image",
            post(handlers::control_vision::find_image_handler),
        )
        .route(
            "/api/control/snap-diff",
            post(handlers::control_vision::snap_diff_handler),
        )
        .route(
            "/api/control/click-and-diff",
            post(handlers::control_vision::click_and_diff_handler),
        )
        .route(
            "/api/control/input",
            post(handlers::control::control_input_handler),
        )
        .route(
            "/api/control/browser/status",
            get(handlers::control::get_browser_status_handler),
        )
        .route(
            "/api/control/browser/start",
            post(handlers::control::start_browser_handler),
        )
        .route(
            "/api/control/browser/stop",
            post(handlers::control::stop_browser_handler),
        )
        .route(
            "/api/control/cdp/{*path}",
            any(handlers::control::cdp_http_proxy_handler),
        )
        .route(
            "/ws/control/cdp/{*path}",
            get(handlers::control::cdp_ws_proxy_handler),
        )
        .route(
            "/api/servers/{id}/control/status",
            get(handlers::control::get_server_control_status_handler),
        )
        .route(
            "/api/servers/{id}/control/provision",
            post(handlers::control::provision_server_control_handler),
        )
        // WebSocket terminal multiplexer route
        .route(
            "/ws/terminal/{id}",
            get(handlers::terminal_ws::ws_terminal_handler),
        )
        // Static file SPA fallback
        .fallback(static_file_handler)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth_middleware,
        ))
        .layer(middleware::from_fn_with_state(state.clone(), lan_guard))
        .layer(cors)
        .with_state(state)
}

pub async fn static_file_handler(
    State(_state): State<AppState>,
    _method: Method,
    uri: axum::http::Uri,
    headers: HeaderMap,
    _body: Bytes,
) -> impl IntoResponse {
    let raw_path = uri.path().trim_start_matches('/');
    let rel_path = if raw_path.is_empty() {
        "index.html"
    } else {
        raw_path
    };

    // Prevent directory traversal: reject paths containing ParentDir (".."), RootDir, Prefix, or ':'
    let has_traversal = rel_path.contains(':')
        || std::path::Path::new(rel_path).components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        });
    if has_traversal {
        return (StatusCode::FORBIDDEN, "Access denied").into_response();
    }

    // 1. Only allow disk dist/ overrides in debug builds or explicit dev opt-in.
    //    In release builds, serving ./dist from an arbitrary CWD would expose
    //    window.__VERON_TOKEN__ to untrusted files in that directory.
    let allow_disk_dist =
        cfg!(debug_assertions) || std::env::var("VERON_DEV_DIST").ok().as_deref() == Some("1");
    let disk_roots = [
        std::path::PathBuf::from("./dist"),
        std::path::PathBuf::from("../dist"),
    ];
    if allow_disk_dist {
        for root in &disk_roots {
            if let Ok(canon_root) = root.canonicalize() {
                let target = canon_root.join(rel_path);
                if let Ok(canon_target) = target.canonicalize() {
                    if canon_target.starts_with(&canon_root) && canon_target.is_file() {
                        if let Ok(data) = std::fs::read(&canon_target) {
                            let mime = mime_guess::from_path(rel_path).first_or_octet_stream();
                            return ([(header::CONTENT_TYPE, mime.as_ref())], data).into_response();
                        }
                    }
                }
            }
        }
    }

    // 2. Embedded assets fallback (pure portable executable support for Veron frontend)
    if let Some(content) = FrontendAssets::get(rel_path) {
        let mime = mime_guess::from_path(rel_path).first_or_octet_stream();
        return ([(header::CONTENT_TYPE, mime.as_ref())], content.data).into_response();
    }

    // 3. SPA fallback to index.html (strictly for top-level browser page loads, never for iframes or subresources)
    let is_iframe_request = headers
        .get("sec-fetch-dest")
        .and_then(|v| v.to_str().ok())
        .map(|v| v == "iframe")
        .unwrap_or(false);

    let has_file_extension = rel_path.contains('.');
    let is_spa_page_route = !is_iframe_request && (!has_file_extension || rel_path == "index.html");

    if is_spa_page_route {
        if allow_disk_dist {
            for root in &disk_roots {
                if let Ok(canon_root) = root.canonicalize() {
                    let index_path = canon_root.join("index.html");
                    if index_path.exists() && index_path.is_file() {
                        if let Ok(data) = std::fs::read(&index_path) {
                            return (
                                [
                                    (header::CONTENT_TYPE, "text/html"),
                                    (header::X_FRAME_OPTIONS, "SAMEORIGIN"),
                                ],
                                data,
                            )
                                .into_response();
                        }
                    }
                }
            }
        }
        if let Some(content) = FrontendAssets::get("index.html") {
            return (
                [
                    (header::CONTENT_TYPE, "text/html"),
                    (header::X_FRAME_OPTIONS, "SAMEORIGIN"),
                ],
                content.data,
            )
                .into_response();
        }
    }

    (StatusCode::NOT_FOUND, "Not found").into_response()
}
