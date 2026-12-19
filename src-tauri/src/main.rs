#![windows_subsystem = "windows"]

mod browser;
mod browser_bridge;
mod captures;
mod clipboard;
mod control;
mod crypto;
mod fs_policy;
mod logging;
mod open_folder;
mod ports;
mod pty;
mod remote_exec;
mod reverse_tunnel;
mod server;
mod session;
mod ssh;
mod updater;
mod win_platform;

use browser::{BrowserAction, BrowserEvent, BrowserState, RectDto};
use server::{create_router, get_network_interfaces, AppState, DEFAULT_PORT};
use session::paths::VeronPaths;
use session::SessionManager;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::{Window, WindowBuilder},
};
use wry::WebViewBuilder;

#[cfg(windows)]
extern "system" {
    fn AttachConsole(dwProcessId: u32) -> i32;
}

enum ExistingInstance {
    None,
    GuiShown,
    DaemonReady(String),
}

fn read_canonical_token(paths: &VeronPaths) -> String {
    if let Ok(tok) = std::fs::read_to_string(paths.token_file()) {
        let trimmed = tok.trim().to_string();
        if !trimmed.is_empty() {
            return trimmed;
        }
    }
    std::env::current_dir()
        .ok()
        .and_then(|d| std::fs::read_to_string(d.join(".veron").join("session.token")).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn send_local_http_request(
    port: u16,
    method: &str,
    path: &str,
    token: &str,
    body: Option<&str>,
) -> Option<u16> {
    use std::io::{Read, Write};
    use std::net::{IpAddr, Ipv4Addr, TcpStream};
    use std::time::Duration;

    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(250)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));

    let auth_header = if token.is_empty() {
        String::new()
    } else {
        format!("Authorization: Bearer {}\r\n", token)
    };
    let (content_type, body_bytes) = match body {
        Some(b) => ("Content-Type: application/json\r\n", b.as_bytes()),
        None => ("", &b""[..]),
    };

    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{auth_header}{content_type}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body_bytes.len()
    );
    stream.write_all(req.as_bytes()).ok()?;
    if !body_bytes.is_empty() {
        stream.write_all(body_bytes).ok()?;
    }

    let mut buf = [0u8; 256];
    let n = stream.read(&mut buf).unwrap_or(0);
    let resp = String::from_utf8_lossy(&buf[..n]);
    let status_line = resp.lines().next()?;
    status_line.split_whitespace().nth(1)?.parse::<u16>().ok()
}

fn probe_existing_instance(port: u16, paths: &VeronPaths, show_window: bool) -> ExistingInstance {
    let token = read_canonical_token(paths);
    let show_status = if show_window {
        send_local_http_request(port, "POST", "/api/system/show", &token, None)
    } else {
        // Check if daemon or GUI is alive without forcing the window visible.
        send_local_http_request(port, "GET", "/api/system", &token, None)
    };

    match show_status {
        Some(200) => ExistingInstance::GuiShown,
        Some(503) => ExistingInstance::DaemonReady(token),
        _ => ExistingInstance::None,
    }
}

fn spawn_detached_daemon(
    port: u16,
    paths: &VeronPaths,
    start_reverse_tunnel: bool,
) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let mut cmd = std::process::Command::new(exe);
    cmd.args([
        "--daemon",
        "--port",
        &port.to_string(),
        "--data-dir",
        &paths.root().to_string_lossy(),
    ]);
    if start_reverse_tunnel {
        cmd.arg("--reverse-tunnel");
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // DETACHED_PROCESS | CREATE_NO_WINDOW
        cmd.creation_flags(0x00000008 | pty::CREATE_NO_WINDOW);
    }

    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to spawn detached daemon: {e}"))?;

    for _ in 0..60 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let token = read_canonical_token(paths);
        if !token.is_empty()
            && send_local_http_request(port, "GET", "/api/system", &token, None) == Some(200)
        {
            return Ok(token);
        }
    }

    Err(format!(
        "Detached Veron daemon did not become ready on port {}",
        port
    ))
}

fn load_daemon_mode_enabled(paths: &VeronPaths) -> bool {
    let vault = crypto::StateVault::load_or_create(paths.root())
        .unwrap_or_else(|_| crypto::StateVault::ephemeral());
    session::storage::load_or_init_settings(&paths.settings_file(), &vault).daemon_mode_enabled
}

fn build_main_webview(
    window: &Window,
    web_context: &mut wry::WebContext,
    port: u16,
    auth_token: &str,
    browser_proxy: Option<EventLoopProxy<BrowserEvent>>,
) -> Result<wry::WebView, wry::Error> {
    let app_url = format!("http://localhost:{}", port);
    let mut webview_builder = WebViewBuilder::new_with_web_context(web_context)
        .with_url(&app_url)
        .with_clipboard(true);

    if !auth_token.is_empty() {
        let token_literal =
            serde_json::to_string(auth_token).unwrap_or_else(|_| "\"\"".to_string());
        let init_script = format!(
            "(function(){{if(window.location.origin==='http://localhost:{port}'||window.location.origin==='http://127.0.0.1:{port}'){{window.__VERON_TOKEN__={tok};}}}})();",
            port = port,
            tok = token_literal
        );
        webview_builder = webview_builder.with_initialization_script(&init_script);
    }

    let ipc_proxy = browser_proxy.clone();
    let wv = webview_builder
        .with_ipc_handler(move |req| {
            let body = req.body().as_str();
            if body == "window:quit" {
                if let Some(ref proxy) = ipc_proxy {
                    let _ = proxy.send_event(BrowserEvent::TrayQuit);
                }
                return;
            }
            let action = match body {
                "window:drag" => Some(browser::WindowControlAction::Drag),
                "window:minimize" => Some(browser::WindowControlAction::Minimize),
                "window:toggle_maximize" => Some(browser::WindowControlAction::ToggleMaximize),
                "window:close" => Some(browser::WindowControlAction::Close),
                _ => None,
            };
            if let (Some(action), Some(ref proxy)) = (action, &ipc_proxy) {
                let _ = proxy.send_event(BrowserEvent::WindowControl(action));
            }
        })
        .with_new_window_req_handler(|url, _| {
            let _ = ports::open_browser_url(&url);
            wry::NewWindowResponse::Deny
        })
        .build(window)?;

    if let Some(proxy) = browser_proxy {
        win_platform::attach_webview_process_failed_handler(&wv, proxy, false);
    }

    Ok(wv)
}

fn spawn_gui_bridge_listener(port: u16, auth_token: String, proxy: EventLoopProxy<BrowserEvent>) {
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(_) => return,
        };
        rt.block_on(async move {
            use futures::StreamExt;
            let client = match reqwest::Client::builder().build() {
                Ok(c) => c,
                Err(_) => return,
            };
            let url = format!("http://127.0.0.1:{}/api/gui-bridge/events", port);
            loop {
                let mut req = client.get(&url);
                if !auth_token.is_empty() {
                    req = req.header("Authorization", format!("Bearer {}", auth_token));
                }
                match req.send().await {
                    Ok(resp) if resp.status().is_success() => {
                        let mut stream = resp.bytes_stream();
                        let mut buf = Vec::<u8>::new();
                        while let Some(chunk_res) = stream.next().await {
                            match chunk_res {
                                Ok(chunk) => {
                                    buf.extend_from_slice(&chunk);
                                    while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
                                        let line: Vec<u8> = buf.drain(..=pos).collect();
                                        let text = String::from_utf8_lossy(&line);
                                        let trimmed = text.trim();
                                        if trimmed.is_empty() {
                                            continue;
                                        }
                                        if let Ok(ev) =
                                            serde_json::from_str::<BrowserEvent>(trimmed)
                                        {
                                            let is_shutdown =
                                                matches!(ev, BrowserEvent::ShutdownGui);
                                            let _ = proxy.send_event(ev);
                                            if is_shutdown {
                                                return;
                                            }
                                        }
                                    }
                                }
                                Err(_) => break,
                            }
                        }
                    }
                    _ => {}
                }
                tokio::time::sleep(std::time::Duration::from_millis(800)).await;
            }
        });
    });
}

fn push_remote_browser_state(port: u16, auth_token: &str, state: &BrowserState) {
    if let Ok(body) = serde_json::to_string(state) {
        let _ = send_local_http_request(
            port,
            "POST",
            "/api/gui-bridge/state",
            auth_token,
            Some(&body),
        );
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();

    // Fast path for portable self-update helper (`veron-update.exe --apply-update <pid> <target>`)
    if let Some(pos) = args.iter().position(|a| a == "--apply-update") {
        if pos + 2 < args.len() {
            let old_pid = args[pos + 1].parse::<u32>().unwrap_or(0);
            let target = PathBuf::from(&args[pos + 2]);
            if let Err(err) = updater::run_portable_apply_update(old_pid, &target) {
                eprintln!("Portable update failed: {}", err);
                std::process::exit(1);
            }
            return Ok(());
        }
    }

    win_platform::set_app_user_model_id("Veron.Desktop");

    #[cfg(windows)]
    if std::env::var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_err() {
        std::env::set_var(
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
        );
    }

    let server_only = args.iter().any(|arg| {
        arg == "--server-only"
            || arg == "--headless"
            || arg == "--daemon"
            || arg == "-d"
            || arg == "--no-gui"
    });
    let standalone = args.iter().any(|arg| arg == "--standalone");
    let start_minimized = args
        .iter()
        .any(|arg| arg == "--minimized" || arg == "--tray");

    let mut port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(DEFAULT_PORT);

    let mut host: std::net::IpAddr = std::env::var("HOST")
        .ok()
        .and_then(|h| h.parse().ok())
        .unwrap_or_else(|| std::net::IpAddr::V4(std::net::Ipv4Addr::new(127, 0, 0, 1)));

    let mut auth_token: String = std::env::var("VERON_TOKEN").unwrap_or_default();
    let mut no_auth = false;
    let mut start_reverse_tunnel = false;
    let mut data_dir_override: Option<PathBuf> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-p" | "--port" if i + 1 < args.len() => {
                if let Ok(p) = args[i + 1].parse::<u16>() {
                    port = p;
                }
                i += 1;
            }
            "-H" | "--host" if i + 1 < args.len() => {
                if let Ok(h) = args[i + 1].parse::<std::net::IpAddr>() {
                    host = h;
                }
                i += 1;
            }
            "--data-dir" if i + 1 < args.len() => {
                data_dir_override = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            "--lan" => {
                host = std::net::IpAddr::V4(std::net::Ipv4Addr::new(0, 0, 0, 0));
            }
            "-t" | "--token" if i + 1 < args.len() => {
                auth_token = args[i + 1].clone();
                i += 1;
            }
            "--no-auth" => {
                no_auth = true;
            }
            "--reverse-tunnel" => {
                start_reverse_tunnel = true;
            }
            "-h" | "--help" => {
                #[cfg(windows)]
                unsafe {
                    AttachConsole(0xFFFFFFFF);
                }
                println!(
                    "Veron Terminal Multiplexer & Orchestrator v{}",
                    updater::CURRENT_VERSION
                );
                println!("Usage: veron [OPTIONS]");
                println!();
                println!("Options:");
                println!(
                    "  -p, --port <PORT>      Server port (default: {}, or PORT env)",
                    DEFAULT_PORT
                );
                println!(
                    "  -H, --host <HOST>      Server bind host (default: 127.0.0.1, or HOST env)"
                );
                println!("      --data-dir <DIR>   Override canonical data directory");
                println!(
                    "      --lan              Bind to 0.0.0.0 (expose to local network/Wi-Fi)"
                );
                println!("  -t, --token <TOKEN>    Custom auth token (default: auto-generated)");
                println!(
                    "      --no-auth          Disable authentication token (insecure dev mode)"
                );
                println!("  -d, --daemon           Run in headless / background daemon mode (no desktop window)");
                println!("      --standalone       Run server and GUI in a single process");
                println!("      --minimized        Start hidden in system tray");
                println!("      --headless         Same as --daemon");
                println!("      --server-only      Same as --daemon");
                println!("  -h, --help             Show this help message");
                return Ok(());
            }
            _ => {}
        }
        i += 1;
    }

    let veron_paths = VeronPaths::resolve(data_dir_override);
    logging::init_logging(&veron_paths.logs_dir());
    veron_paths.migrate_legacy_if_needed();
    updater::cleanup_previous_update_artifacts(&veron_paths.updates_dir());

    tracing::info!(
        version = updater::CURRENT_VERSION,
        data_dir = %veron_paths.root().display(),
        daemon = server_only,
        standalone = standalone,
        "Starting Veron"
    );

    // Desktop launch: check if a GUI is already visible or a detached daemon is alive.
    let mut attached_daemon_token: Option<String> = None;
    if !server_only {
        match probe_existing_instance(port, &veron_paths, !start_minimized) {
            ExistingInstance::GuiShown => {
                tracing::info!("Activated existing Veron GUI instance on port {}", port);
                return Ok(());
            }
            ExistingInstance::DaemonReady(tok) => {
                tracing::info!(
                    "Attaching desktop GUI to running detached daemon on port {}",
                    port
                );
                attached_daemon_token = Some(tok);
            }
            ExistingInstance::None => {
                let want_daemon = !standalone
                    && host.is_loopback()
                    && !no_auth
                    && auth_token.is_empty()
                    && load_daemon_mode_enabled(&veron_paths);
                if want_daemon {
                    match spawn_detached_daemon(port, &veron_paths, start_reverse_tunnel) {
                        Ok(tok) => {
                            tracing::info!(
                                "Spawned and attached to detached Veron daemon on port {}",
                                port
                            );
                            attached_daemon_token = Some(tok);
                        }
                        Err(err) => {
                            tracing::warn!(
                                "Detached daemon launch failed ({}), falling back to standalone mode",
                                err
                            );
                        }
                    }
                }
            }
        }
    }

    // Mode A: Attached GUI shell connected to an already-running detached daemon.
    if let Some(daemon_token) = attached_daemon_token {
        return run_gui_shell(
            port,
            daemon_token,
            veron_paths,
            start_minimized,
            true,
            None,
            None,
            None,
            Arc::new(parking_lot::RwLock::new(BrowserState::default())),
        );
    }

    // Mode B: Daemon (`--daemon`) or Standalone single-process mode.
    if no_auth {
        auth_token.clear();
    } else if auth_token.is_empty() {
        auth_token = uuid::Uuid::new_v4().to_string();
    }

    if !auth_token.is_empty() {
        if let Err(err) =
            crypto::write_secret_file(&veron_paths.token_file(), auth_token.as_bytes())
        {
            tracing::warn!("Failed to write canonical session token file: {}", err);
        }
    }

    #[cfg(windows)]
    if server_only {
        unsafe {
            AttachConsole(0xFFFFFFFF); // ATTACH_PARENT_PROCESS
        }
    }

    let session_manager = Arc::new(SessionManager::with_paths(veron_paths.clone()));
    let session_manager_for_server = session_manager.clone();
    let session_manager_for_events = session_manager.clone();
    let session_manager_for_sig = session_manager.clone();

    let tunnel_supervisor = reverse_tunnel::ReverseTunnelSupervisor::new();
    let tunnel_for_server = tunnel_supervisor.clone();
    let tunnel_for_sig = tunnel_supervisor.clone();
    let tunnel_for_ctrlc = tunnel_supervisor.clone();
    let tunnel_for_events = tunnel_supervisor.clone();

    let control_manager = control::ControlManager::new(session_manager.clone());
    control_manager.start_hotkey_listener();
    let control_for_server = control_manager.clone();
    let control_for_sig = control_manager.clone();
    let control_for_ctrlc = control_manager.clone();

    let updater_manager = Arc::new(updater::UpdaterManager::new(veron_paths.updates_dir()));
    let updater_for_server = updater_manager.clone();

    let (shutdown_tx, shutdown_rx_daemon) = tokio::sync::watch::channel(false);
    let shutdown_tx = Arc::new(shutdown_tx);
    let shutdown_tx_for_server = shutdown_tx.clone();
    let shutdown_rx_for_server = shutdown_tx.subscribe();

    let (gui_bridge_tx, _) = tokio::sync::broadcast::channel(64);
    let gui_bridge_clients = Arc::new(std::sync::atomic::AtomicUsize::new(0));

    let auth_token_arc = Arc::new(auth_token.clone());
    let auth_token_for_server = auth_token_arc.clone();

    let (event_loop, browser_proxy) = if !server_only {
        let el = EventLoopBuilder::<BrowserEvent>::with_user_event().build();
        let proxy = el.create_proxy();
        (Some(el), Some(proxy))
    } else {
        (None, None)
    };

    let browser_state = Arc::new(parking_lot::RwLock::new(BrowserState::default()));
    let browser_state_for_server = browser_state.clone();
    let browser_proxy_for_server = browser_proxy.clone();

    let (bind_tx, bind_rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);

    // Start background Tokio runtime for ConPTY engine, periodic tasks, and Axum server
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().expect("Failed to create Tokio runtime");
        rt.block_on(async move {
            let restored_count = session_manager_for_server.restore_session_snapshot(
                port,
                if auth_token_for_server.is_empty() {
                    None
                } else {
                    Some(auth_token_for_server.as_str())
                },
            );

            if restored_count == 0 {
                let initial_cwd = session_manager_for_server.get_default_cwd();
                let default_name = if cfg!(target_os = "windows") {
                    "PowerShell 1".to_string()
                } else {
                    "Bash 1".to_string()
                };

                let _ = session_manager_for_server.create_session(
                    None,
                    Some(initial_cwd),
                    Some(default_name),
                    Some("default".into()),
                    None,
                    None,
                    None,
                    24,
                    80,
                );
            }

            // Periodic capture TTL sweep (local + remote SSH servers) on startup + every 30 min.
            {
                let captures_manager = session_manager_for_server.clone();
                let mut stop_rx = shutdown_tx_for_server.subscribe();
                tokio::spawn(async move {
                    let mut interval =
                        tokio::time::interval(std::time::Duration::from_secs(30 * 60));
                    loop {
                        tokio::select! {
                            _ = interval.tick() => {
                                let mgr = captures_manager.clone();
                                let _ = tokio::task::spawn_blocking(move || {
                                    match crate::session::capture_retention::apply_capture_retention(&mgr) {
                                        Ok((deleted, freed)) if deleted > 0 => {
                                            tracing::info!(
                                                "Local capture TTL cleanup removed {} file(s), freed {} byte(s)",
                                                deleted,
                                                freed
                                            );
                                        }
                                        Ok(_) => {}
                                        Err(e) => tracing::warn!("Capture retention sweep failed: {}", e),
                                    }
                                    let (rdel, rfreed) =
                                        crate::session::capture_retention::apply_remote_capture_retention(&mgr);
                                    if rdel > 0 {
                                        tracing::info!(
                                            "Remote capture TTL cleanup removed {} file(s), freed {} byte(s)",
                                            rdel,
                                            rfreed
                                        );
                                    }
                                })
                                .await;
                            }
                            _ = stop_rx.changed() => {
                                if *stop_rx.borrow() {
                                    break;
                                }
                            }
                        }
                    }
                });
            }

            // Periodic encrypted session snapshot checkpoint every 15 seconds.
            {
                let snap_manager = session_manager_for_server.clone();
                let mut stop_rx = shutdown_tx_for_server.subscribe();
                tokio::spawn(async move {
                    let mut interval = tokio::time::interval(std::time::Duration::from_secs(15));
                    interval.tick().await; // skip immediate tick at t=0
                    loop {
                        tokio::select! {
                            _ = interval.tick() => {
                                let mgr = snap_manager.clone();
                                let _ = tokio::task::spawn_blocking(move || {
                                    if !mgr.list_sessions().is_empty() {
                                        let _ = mgr.save_session_snapshot();
                                    }
                                }).await;
                            }
                            _ = stop_rx.changed() => {
                                if *stop_rx.borrow() {
                                    break;
                                }
                            }
                        }
                    }
                });
            }

            // Background update check on startup (+ every 6 hours) when enabled.
            {
                let upd_manager = updater_for_server.clone();
                let upd_session_mgr = session_manager_for_server.clone();
                let mut stop_rx = shutdown_tx_for_server.subscribe();
                tokio::spawn(async move {
                    tokio::select! {
                        _ = tokio::time::sleep(std::time::Duration::from_secs(6)) => {}
                        _ = stop_rx.changed() => {
                            if *stop_rx.borrow() {
                                return;
                            }
                        }
                    }
                    let mut interval =
                        tokio::time::interval(std::time::Duration::from_secs(6 * 3600));
                    loop {
                        tokio::select! {
                            _ = interval.tick() => {
                                if upd_session_mgr.get_settings().auto_check_updates {
                                    let snap = upd_manager.check_for_updates().await;
                                    tracing::info!(
                                        status = ?snap.status,
                                        latest = ?snap.latest_version,
                                        "Auto-update check finished"
                                    );
                                }
                            }
                            _ = stop_rx.changed() => {
                                if *stop_rx.borrow() {
                                    break;
                                }
                            }
                        }
                    }
                });
            }

            let lan_enabled = Arc::new(std::sync::atomic::AtomicBool::new(!host.is_loopback()));

            let state = AppState {
                manager: session_manager_for_server.clone(),
                port,
                auth_token: auth_token_for_server.clone(),
                browser_proxy: browser_proxy_for_server,
                browser_state: browser_state_for_server,
                lan_enabled,
                bind_addr: host,
                lan_shutdown: Arc::new(parking_lot::Mutex::new(None)),
                tunnel_supervisor: tunnel_for_server.clone(),
                control: control_for_server.clone(),
                updater: updater_for_server,
                daemon_mode: server_only,
                shutdown_tx: shutdown_tx_for_server,
                gui_bridge_tx,
                gui_bridge_clients,
            };

            let persisted_tunnel = session_manager_for_server
                .get_settings()
                .reverse_tunnel_enabled;
            if start_reverse_tunnel || persisted_tunnel {
                tunnel_for_server.set_enabled(true);
            }

            let router = create_router(state);
            let addr = SocketAddr::new(host, port);
            match tokio::net::TcpListener::bind(addr).await {
                Ok(listener) => {
                    let _ = bind_tx.send(Ok(()));
                    tunnel_for_server.start(
                        session_manager_for_server.clone(),
                        port,
                        auth_token_for_server,
                    );
                    let make_service = router.into_make_service_with_connect_info::<SocketAddr>();
                    use axum::serve::ListenerExt;
                    let listener = listener.tap_io(|tcp_stream| {
                        let _ = tcp_stream.set_nodelay(true);
                    });
                    let mut rx = shutdown_rx_for_server;
                    let shutdown_fut = async move {
                        while !*rx.borrow() {
                            if rx.changed().await.is_err() {
                                break;
                            }
                        }
                    };
                    if let Err(e) = axum::serve(listener, make_service)
                        .with_graceful_shutdown(shutdown_fut)
                        .await
                    {
                        tracing::error!("Axum server error: {}", e);
                    }
                }
                Err(err) => {
                    let msg = format!("Failed to bind to {}: {}", addr, err);
                    eprintln!("ERROR: {}", msg);
                    let _ = bind_tx.send(Err(msg));
                }
            }
        });
    });

    let (ip, _) = get_network_interfaces();
    let win_type = if cfg!(target_os = "windows") {
        "Windows Native Active (WebView2)"
    } else if cfg!(target_os = "macos") {
        "macOS Native Active (WebKit)"
    } else {
        "Linux Native Active (WebKitGTK)"
    };
    let pty_engine = if cfg!(target_os = "windows") {
        "Windows Native Active (ConPTY)"
    } else {
        "POSIX Native Active (PTY)"
    };

    let bind_desc = if host.is_loopback() {
        format!("http://127.0.0.1:{} (Loopback)", port)
    } else {
        format!("http://{}:{} (LAN Exposed)", ip, port)
    };

    println!("\n╔═══════════════════════════════════════════════════════════╗");
    println!("║                   VERON NATIVE DESKTOP                    ║");
    println!("╠═══════════════════════════════════════════════════════════╣");
    println!("║  Desktop Window: {:<40} ║", win_type);
    println!("║  Server Address: {:<40} ║", bind_desc);
    println!("║  Terminal Engine: {:<39} ║", pty_engine);
    println!("╚═══════════════════════════════════════════════════════════╝\n");

    match bind_rx.recv_timeout(std::time::Duration::from_secs(10)) {
        Ok(Ok(())) => {}
        Ok(Err(msg)) => {
            control_manager.shutdown();
            tunnel_supervisor.shutdown();
            session_manager.close_all();
            return Err(msg.into());
        }
        Err(_) => {
            control_manager.shutdown();
            tunnel_supervisor.shutdown();
            session_manager.close_all();
            return Err(format!("Timed out waiting for Veron HTTP server on port {}", port).into());
        }
    }

    if server_only {
        println!("Running in daemon / headless mode. Press Ctrl+C to exit.");
        if !auth_token.is_empty() {
            println!("Veron Security Token: {}", auth_token);
            println!(
                "Web Access URL      : http://localhost:{}?token={}",
                port, auth_token
            );
        }
        let rt_sig = tokio::runtime::Runtime::new().expect("Failed to create signal runtime");
        let mut stop_rx = shutdown_rx_daemon;
        rt_sig.block_on(async move {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {
                    tracing::info!("Daemon received Ctrl+C; saving snapshot and shutting down");
                }
                _ = async {
                    while !*stop_rx.borrow() {
                        if stop_rx.changed().await.is_err() {
                            break;
                        }
                    }
                } => {
                    tracing::info!("Daemon received API shutdown signal");
                }
            }
            let _ = session_manager_for_sig.save_session_snapshot();
            control_for_sig.shutdown();
            tunnel_for_sig.shutdown();
            session_manager_for_sig.close_all();
            std::process::exit(0);
        });
        return Ok(());
    }

    // Handle Ctrl+C in standalone desktop mode
    let session_manager_for_ctrlc = session_manager.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        if let Ok(rt) = rt {
            rt.block_on(async {
                if tokio::signal::ctrl_c().await.is_ok() {
                    let _ = session_manager_for_ctrlc.save_session_snapshot();
                    control_for_ctrlc.shutdown();
                    tunnel_for_ctrlc.shutdown();
                    session_manager_for_ctrlc.close_all();
                    std::process::exit(0);
                }
            });
        }
    });

    run_gui_shell(
        port,
        auth_token,
        veron_paths,
        start_minimized,
        false,
        event_loop,
        Some(session_manager_for_events),
        Some(tunnel_for_events),
        browser_state,
    )
}

#[allow(clippy::too_many_arguments)]
fn run_gui_shell(
    port: u16,
    auth_token: String,
    veron_paths: VeronPaths,
    start_minimized: bool,
    attached_to_daemon: bool,
    existing_event_loop: Option<tao::event_loop::EventLoop<BrowserEvent>>,
    local_manager: Option<Arc<SessionManager>>,
    local_tunnel: Option<Arc<reverse_tunnel::ReverseTunnelSupervisor>>,
    browser_state: Arc<parking_lot::RwLock<BrowserState>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = existing_event_loop
        .unwrap_or_else(|| EventLoopBuilder::<BrowserEvent>::with_user_event().build());
    let browser_proxy = Some(event_loop.create_proxy());

    if attached_to_daemon {
        if let Some(ref proxy) = browser_proxy {
            spawn_gui_bridge_listener(port, auth_token.clone(), proxy.clone());
        }
    }

    const ICON_RGBA: &[u8] = include_bytes!("../assets/icon_64.rgba");
    let window_icon = tao::window::Icon::from_rgba(ICON_RGBA.to_vec(), 64, 64).ok();

    let mut window_builder = WindowBuilder::new()
        .with_title("Veron")
        .with_decorations(false)
        .with_visible(!start_minimized)
        .with_inner_size(LogicalSize::new(1366.0, 820.0))
        .with_min_inner_size(LogicalSize::new(800.0, 600.0));

    if let Some(icon) = window_icon {
        window_builder = window_builder.with_window_icon(Some(icon));
    }

    let window = window_builder.build(&event_loop)?;

    #[cfg(windows)]
    let _tray_icon = {
        use tray_icon::menu::{Menu, MenuEvent, MenuItem};
        use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

        let tray_menu = Menu::new();
        let open_item = MenuItem::new("Open Veron", true, None);
        let quit_item = MenuItem::new("Quit Veron", true, None);
        let open_id = open_item.id().clone();
        let quit_id = quit_item.id().clone();
        let _ = tray_menu.append(&open_item);
        let _ = tray_menu.append(&quit_item);

        if let Some(ref proxy) = browser_proxy {
            let p_click = proxy.clone();
            TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = ev
                {
                    let _ = p_click.send_event(BrowserEvent::TrayShow);
                }
            }));

            let p_menu = proxy.clone();
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |ev: MenuEvent| {
                if ev.id == open_id {
                    let _ = p_menu.send_event(BrowserEvent::TrayShow);
                } else if ev.id == quit_id {
                    let _ = p_menu.send_event(BrowserEvent::TrayQuit);
                }
            })));
        }

        tray_icon::Icon::from_rgba(ICON_RGBA.to_vec(), 64, 64)
            .ok()
            .and_then(|icon| {
                TrayIconBuilder::new()
                    .with_menu(Box::new(tray_menu))
                    .with_tooltip("Veron (running in tray)")
                    .with_icon(icon)
                    .build()
                    .ok()
            })
    };

    let main_webview_data_dir = veron_paths.webview_data_dir();
    let _ = std::fs::create_dir_all(&main_webview_data_dir);
    let mut main_web_context = wry::WebContext::new(Some(main_webview_data_dir.clone()));

    let mut main_webview: Option<wry::WebView> = Some(build_main_webview(
        &window,
        &mut main_web_context,
        port,
        &auth_token,
        browser_proxy.clone(),
    )?);
    let mut main_web_context_guard = Some(main_web_context);

    struct ChildBrowserSession {
        webview: wry::WebView,
        server_id: Option<String>,
        proxy_port: Option<u16>,
        last_url: String,
        last_bounds: RectDto,
    }

    let mut child_session: Option<ChildBrowserSession> = None;
    let browser_state_for_events = browser_state;
    let browser_proxy_for_events = browser_proxy;
    let mut recovery_timestamps: Vec<std::time::Instant> = Vec::new();

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        let sync_browser_state = |state_lock: &parking_lot::RwLock<BrowserState>| {
            if attached_to_daemon {
                let snapshot = state_lock.read().clone();
                push_remote_browser_state(port, &auth_token, &snapshot);
            }
        };

        match event {
            Event::UserEvent(browser_event) => match browser_event {
                BrowserEvent::Show {
                    url,
                    bounds,
                    server_id,
                    proxy_port,
                } => {
                    let rect: wry::Rect = bounds.clone().into();
                    let needs_recreate = match &child_session {
                        Some(s) => s.server_id != server_id || s.proxy_port != proxy_port,
                        None => true,
                    };

                    if needs_recreate {
                        child_session = None;

                        let profile_dir = veron_paths.browser_profile(server_id.as_deref());
                        let _ = std::fs::create_dir_all(&profile_dir);

                        let mut web_context = wry::WebContext::new(Some(profile_dir));
                        let hide_scrollbars_script = r#"
(function() {
    function injectScrollbarsCss() {
        if (!document.getElementById('__veron_hide_scrollbars')) {
            var s = document.createElement('style');
            s.id = '__veron_hide_scrollbars';
            s.textContent = '* { scrollbar-width: none !important; -ms-overflow-style: none !important; } *::-webkit-scrollbar { width: 0px !important; height: 0px !important; display: none !important; background: transparent !important; }';
            (document.head || document.documentElement).appendChild(s);
        }
    }
    if (document.readyState === 'loading') {
        document.addEventListener('DOMContentLoaded', injectScrollbarsCss);
    }
    injectScrollbarsCss();
    if (document.documentElement) {
        var obs = new MutationObserver(function() {
            if (!document.getElementById('__veron_hide_scrollbars')) {
                injectScrollbarsCss();
            }
        });
        obs.observe(document.documentElement, { childList: true, subtree: true });
    }
})();
"#;
                        let mut init_script = String::from(browser_bridge::BRIDGE_SCRIPT);
                        init_script.push('\n');
                        init_script.push_str(hide_scrollbars_script);

                        let mut builder =
                            wry::WebViewBuilder::new_with_web_context(&mut web_context)
                                .with_bounds(rect)
                                .with_visible(true)
                                .with_url(&url)
                                .with_initialization_script(&init_script);

                        if let Some(p) = proxy_port {
                            builder = builder.with_proxy_config(wry::ProxyConfig::Socks5(
                                wry::ProxyEndpoint {
                                    host: "127.0.0.1".into(),
                                    port: p.to_string(),
                                },
                            ));
                        }

                        let state_clone = browser_state_for_events.clone();
                        let page_loaded_proxy = browser_proxy_for_events.clone();
                        let auth_for_cb = auth_token.clone();
                        builder = builder.with_on_page_load_handler(move |ev, page_url| {
                            match ev {
                                wry::PageLoadEvent::Finished => {
                                    {
                                        let mut lock = state_clone.write();
                                        lock.current_url = page_url;
                                        lock.is_loading = false;
                                    }
                                    if attached_to_daemon {
                                        let snap = state_clone.read().clone();
                                        push_remote_browser_state(port, &auth_for_cb, &snap);
                                    }
                                    if let Some(ref proxy) = page_loaded_proxy {
                                        let _ = proxy.send_event(BrowserEvent::PageLoaded);
                                    }
                                }
                                wry::PageLoadEvent::Started => {
                                    let mut lock = state_clone.write();
                                    lock.is_loading = true;
                                }
                            }
                        });

                        let state_clone2 = browser_state_for_events.clone();
                        let auth_for_title = auth_token.clone();
                        builder = builder.with_document_title_changed_handler(move |title| {
                            {
                                let mut lock = state_clone2.write();
                                lock.title = title;
                            }
                            if attached_to_daemon {
                                let snap = state_clone2.read().clone();
                                push_remote_browser_state(port, &auth_for_title, &snap);
                            }
                        });

                        let downloads_dir = veron_paths.downloads();
                        let _ = std::fs::create_dir_all(&downloads_dir);
                        builder = builder.with_download_started_handler(
                            move |url: String, dest_path: &mut std::path::PathBuf| {
                                *dest_path =
                                    browser::download_target(&downloads_dir, &url, dest_path);
                                true
                            },
                        );

                        match builder.build_as_child(&window) {
                            Ok(wv) => {
                                if let Some(ref proxy) = browser_proxy_for_events {
                                    win_platform::attach_webview_process_failed_handler(
                                        &wv,
                                        proxy.clone(),
                                        true,
                                    );
                                }
                                let can_back = wv.can_go_back().unwrap_or(false);
                                let can_fwd = wv.can_go_forward().unwrap_or(false);
                                {
                                    let mut lock = browser_state_for_events.write();
                                    lock.is_visible = true;
                                    lock.current_url = url.clone();
                                    lock.can_go_back = can_back;
                                    lock.can_go_forward = can_fwd;
                                    lock.server_id = server_id.clone();
                                }
                                sync_browser_state(&browser_state_for_events);

                                child_session = Some(ChildBrowserSession {
                                    webview: wv,
                                    server_id,
                                    proxy_port,
                                    last_url: url,
                                    last_bounds: bounds,
                                });
                            }
                            Err(err) => {
                                tracing::error!("Failed to create native child WebView: {}", err);
                            }
                        }
                    } else if let Some(ref mut session) = child_session {
                        let _ = session.webview.set_bounds(rect);
                        let _ = session.webview.set_visible(true);
                        session.last_bounds = bounds;
                        let already_loaded = browser_state_for_events.read().current_url == url;
                        if !already_loaded {
                            let _ = session.webview.load_url(&url);
                            session.last_url = url.clone();
                        }
                        let can_back = session.webview.can_go_back().unwrap_or(false);
                        let can_fwd = session.webview.can_go_forward().unwrap_or(false);
                        {
                            let mut lock = browser_state_for_events.write();
                            lock.is_visible = true;
                            lock.current_url = url;
                            lock.can_go_back = can_back;
                            lock.can_go_forward = can_fwd;
                        }
                        sync_browser_state(&browser_state_for_events);
                    }
                }
                BrowserEvent::Hide => {
                    if let Some(ref mut session) = child_session {
                        let _ = session.webview.set_visible(false);
                        {
                            let mut lock = browser_state_for_events.write();
                            lock.is_visible = false;
                        }
                        sync_browser_state(&browser_state_for_events);
                    }
                }
                BrowserEvent::SetBounds { bounds } => {
                    if let Some(ref mut session) = child_session {
                        session.last_bounds = bounds.clone();
                        let _ = session.webview.set_bounds(bounds.into());
                    }
                }
                BrowserEvent::Navigate {
                    url,
                    server_id,
                    proxy_port,
                } => {
                    let needs_recreate = match &child_session {
                        Some(s) => s.server_id != server_id || s.proxy_port != proxy_port,
                        None => true,
                    };
                    if needs_recreate {
                        let scale = window.scale_factor();
                        let bounds = match &child_session {
                            Some(s) => {
                                if let Ok(b) = s.webview.bounds() {
                                    let pos = b.position.to_logical::<f64>(scale);
                                    let sz = b.size.to_logical::<f64>(scale);
                                    RectDto {
                                        x: pos.x,
                                        y: pos.y,
                                        width: sz.width,
                                        height: sz.height,
                                    }
                                } else {
                                    s.last_bounds.clone()
                                }
                            }
                            None => RectDto {
                                x: 0.0,
                                y: 0.0,
                                width: 600.0,
                                height: 600.0,
                            },
                        };
                        if let Some(ref p) = browser_proxy_for_events {
                            let _ = p.send_event(BrowserEvent::Show {
                                url,
                                bounds,
                                server_id,
                                proxy_port,
                            });
                        }
                    } else if let Some(ref mut session) = child_session {
                        let _ = session.webview.load_url(&url);
                        session.last_url = url.clone();
                        let can_back = session.webview.can_go_back().unwrap_or(false);
                        let can_fwd = session.webview.can_go_forward().unwrap_or(false);
                        {
                            let mut lock = browser_state_for_events.write();
                            lock.current_url = url;
                            lock.can_go_back = can_back;
                            lock.can_go_forward = can_fwd;
                        }
                        sync_browser_state(&browser_state_for_events);
                    }
                }
                BrowserEvent::Action { action, value } => {
                    if let Some(ref mut session) = child_session {
                        match action {
                            BrowserAction::Back => {
                                let _ = session.webview.go_back();
                            }
                            BrowserAction::Forward => {
                                let _ = session.webview.go_forward();
                            }
                            BrowserAction::Reload => {
                                let _ = session.webview.reload();
                            }
                            BrowserAction::SetZoom => {
                                let factor = value
                                    .unwrap_or(BrowserState::DEFAULT_ZOOM)
                                    .clamp(BrowserState::MIN_ZOOM, BrowserState::MAX_ZOOM);
                                let _ = session
                                    .webview
                                    .evaluate_script(&browser_bridge::zoom_script(factor));
                                let mut lock = browser_state_for_events.write();
                                lock.zoom_level = factor;
                            }
                            BrowserAction::Print => {
                                let _ = session
                                    .webview
                                    .evaluate_script(browser_bridge::PRINT_SCRIPT);
                            }
                            BrowserAction::Find => {
                                let _ = session
                                    .webview
                                    .evaluate_script(browser_bridge::OPEN_FIND_SCRIPT);
                            }
                            BrowserAction::ClearBrowsingData => {
                                let _ = session
                                    .webview
                                    .evaluate_script(browser_bridge::CLEAR_DATA_SCRIPT);
                            }
                        }
                        let can_back = session.webview.can_go_back().unwrap_or(false);
                        let can_fwd = session.webview.can_go_forward().unwrap_or(false);
                        {
                            let mut lock = browser_state_for_events.write();
                            lock.can_go_back = can_back;
                            lock.can_go_forward = can_fwd;
                        }
                        sync_browser_state(&browser_state_for_events);
                    }
                }
                BrowserEvent::PageLoaded => {
                    if let Some(ref mut session) = child_session {
                        let zoom = browser_state_for_events.read().zoom_level;
                        if (zoom - BrowserState::DEFAULT_ZOOM).abs() > f64::EPSILON {
                            let _ = session
                                .webview
                                .evaluate_script(&browser_bridge::zoom_script(zoom));
                        }
                    }
                }
                BrowserEvent::WebViewProcessFailed {
                    is_child,
                    needs_recreate,
                } => {
                    let now = std::time::Instant::now();
                    recovery_timestamps.retain(|t| now.duration_since(*t).as_secs() < 30);
                    if recovery_timestamps.len() >= 6 {
                        tracing::error!(
                            "WebView2 auto-recovery rate limit reached (6 failures in 30s); skipping"
                        );
                    } else {
                        recovery_timestamps.push(now);
                        if !is_child {
                            if needs_recreate {
                                tracing::warn!(
                                    "Main WebView2 browser process failed; recreating WebView cleanly"
                                );
                                main_webview = None;
                                main_web_context_guard = None;
                                let mut fresh_ctx =
                                    wry::WebContext::new(Some(main_webview_data_dir.clone()));
                                match build_main_webview(
                                    &window,
                                    &mut fresh_ctx,
                                    port,
                                    &auth_token,
                                    browser_proxy_for_events.clone(),
                                ) {
                                    Ok(wv) => {
                                        main_webview = Some(wv);
                                        main_web_context_guard = Some(fresh_ctx);
                                        tracing::info!("Main WebView2 recovered successfully");
                                    }
                                    Err(err) => {
                                        tracing::error!(
                                            "Failed to recreate main WebView2 after crash: {}",
                                            err
                                        );
                                    }
                                }
                            } else if let Some(ref wv) = main_webview {
                                tracing::warn!(
                                    "Main WebView2 renderer process crashed; reloading page"
                                );
                                let _ = wv.reload();
                            }
                        } else if let Some(prev) = child_session.take() {
                            if needs_recreate {
                                tracing::warn!(
                                    "Child WebView2 browser process failed; recreating panel"
                                );
                                if let Some(ref p) = browser_proxy_for_events {
                                    let _ = p.send_event(BrowserEvent::Show {
                                        url: prev.last_url,
                                        bounds: prev.last_bounds,
                                        server_id: prev.server_id,
                                        proxy_port: prev.proxy_port,
                                    });
                                }
                            } else {
                                let _ = prev.webview.reload();
                                child_session = Some(prev);
                            }
                        }
                    }
                }
                BrowserEvent::WindowControl(action) => match action {
                    browser::WindowControlAction::Drag => {
                        let _ = window.drag_window();
                    }
                    browser::WindowControlAction::Minimize => {
                        window.set_minimized(true);
                    }
                    browser::WindowControlAction::ToggleMaximize => {
                        window.set_maximized(!window.is_maximized());
                    }
                    browser::WindowControlAction::Close => {
                        #[cfg(windows)]
                        {
                            window.set_visible(false);
                        }
                        #[cfg(not(windows))]
                        {
                            if attached_to_daemon {
                                // Detach GUI while leaving daemon + terminals running.
                                *control_flow = ControlFlow::Exit;
                            } else {
                                if let Some(ref mgr) = local_manager {
                                    let _ = mgr.save_session_snapshot();
                                }
                                if let Some(ref tun) = local_tunnel {
                                    tun.shutdown();
                                }
                                if let Some(ref mgr) = local_manager {
                                    mgr.close_all();
                                }
                                *control_flow = ControlFlow::Exit;
                            }
                        }
                    }
                },
                BrowserEvent::TrayShow => {
                    window.set_visible(true);
                    window.set_minimized(false);
                    window.set_focus();
                }
                BrowserEvent::TrayQuit => {
                    tracing::info!("Full quit requested; saving snapshot and shutting down");
                    if attached_to_daemon {
                        let _ = send_local_http_request(
                            port,
                            "POST",
                            "/api/system/shutdown",
                            &auth_token,
                            Some(r#"{"save_snapshot":true}"#),
                        );
                    } else {
                        if let Some(ref mgr) = local_manager {
                            let _ = mgr.save_session_snapshot();
                        }
                        if let Some(ref tun) = local_tunnel {
                            tun.shutdown();
                        }
                        if let Some(ref mgr) = local_manager {
                            mgr.close_all();
                        }
                    }
                    *control_flow = ControlFlow::Exit;
                }
                BrowserEvent::ShutdownGui => {
                    tracing::info!("GUI received ShutdownGui event; exiting cleanly");
                    main_webview = None;
                    let _ = main_web_context_guard.take();
                    if !attached_to_daemon {
                        if let Some(ref mgr) = local_manager {
                            let _ = mgr.save_session_snapshot();
                        }
                        if let Some(ref tun) = local_tunnel {
                            tun.shutdown();
                        }
                        if let Some(ref mgr) = local_manager {
                            mgr.close_all();
                        }
                    }
                    *control_flow = ControlFlow::Exit;
                }
            },
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                #[cfg(windows)]
                {
                    window.set_visible(false);
                }
                #[cfg(not(windows))]
                {
                    if attached_to_daemon {
                        *control_flow = ControlFlow::Exit;
                    } else {
                        if let Some(ref mgr) = local_manager {
                            let _ = mgr.save_session_snapshot();
                        }
                        if let Some(ref tun) = local_tunnel {
                            tun.shutdown();
                        }
                        if let Some(ref mgr) = local_manager {
                            mgr.close_all();
                        }
                        *control_flow = ControlFlow::Exit;
                    }
                }
            }
            _ => {}
        }
    });
}
