#![windows_subsystem = "windows"]

mod browser;
mod browser_bridge;
mod captures;
mod clipboard;
mod fs_policy;
mod open_folder;
mod ports;
mod pty;
mod remote_exec;
mod reverse_tunnel;
mod server;
mod session;
mod ssh;

use browser::{BrowserAction, BrowserEvent, BrowserState, RectDto};
use server::{create_router, get_network_interfaces, AppState, DEFAULT_PORT};
use session::SessionManager;
use std::net::SocketAddr;
use std::sync::Arc;
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::WindowBuilder,
};
use wry::WebViewBuilder;

#[cfg(windows)]
extern "system" {
    fn AttachConsole(dwProcessId: u32) -> i32;
}

fn try_activate_existing_instance(port: u16, show_window: bool) -> bool {
    use std::io::{Read, Write};
    use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
    use std::time::Duration;

    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(250)) else {
        return false;
    };
    if !show_window {
        return true;
    }

    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));

    let token = std::env::current_dir()
        .ok()
        .and_then(|d| std::fs::read_to_string(d.join(".veron").join("session.token")).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();

    let auth_header = if token.is_empty() {
        String::new()
    } else {
        format!("Authorization: Bearer {}\r\n", token)
    };
    let req = format!(
        "POST /api/system/show HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n{}Content-Length: 0\r\nConnection: close\r\n\r\n",
        port, auth_header
    );
    if stream.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut buf = [0u8; 256];
    let n = stream.read(&mut buf).unwrap_or(0);
    let resp = String::from_utf8_lossy(&buf[..n]);
    resp.starts_with("HTTP/1.1 200") || resp.starts_with("HTTP/1.0 200")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(windows)]
    if std::env::var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_err() {
        std::env::set_var(
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
        );
    }

    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init();

    let args: Vec<String> = std::env::args().collect();
    let server_only = args.iter().any(|arg| {
        arg == "--server-only"
            || arg == "--headless"
            || arg == "--daemon"
            || arg == "-d"
            || arg == "--no-gui"
    });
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
                println!("Veron Terminal Multiplexer & Orchestrator");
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
                println!(
                    "      --lan              Bind to 0.0.0.0 (expose to local network/Wi-Fi)"
                );
                println!("  -t, --token <TOKEN>    Custom auth token (default: auto-generated)");
                println!(
                    "      --no-auth          Disable authentication token (insecure dev mode)"
                );
                println!("  -d, --daemon           Run in headless / background daemon mode (no desktop window)");
                println!("      --headless         Same as --daemon");
                println!("      --server-only      Same as --daemon");
                println!("  -h, --help             Show this help message");
                return Ok(());
            }
            _ => {}
        }
        i += 1;
    }

    if !server_only && try_activate_existing_instance(port, !start_minimized) {
        return Ok(());
    }

    if no_auth {
        auth_token.clear();
    } else if auth_token.is_empty() {
        auth_token = uuid::Uuid::new_v4().to_string();
    }

    if !auth_token.is_empty() {
        if let Ok(curr) = std::env::current_dir() {
            let veron_dir = curr.join(".veron");
            let _ = std::fs::create_dir_all(&veron_dir);
            let token_path = veron_dir.join("session.token");
            // Create the token file with owner-only permissions atomically on
            // Unix so no local account can read it during a write-then-chmod window.
            #[cfg(unix)]
            {
                use std::io::Write;
                use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
                let _ =
                    std::fs::set_permissions(&veron_dir, std::fs::Permissions::from_mode(0o700));
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .mode(0o600)
                    .open(&token_path)
                {
                    let _ = f.write_all(auth_token.as_bytes());
                }
            }
            #[cfg(not(unix))]
            {
                let _ = std::fs::write(&token_path, &auth_token);
            }
        }
    }

    #[cfg(windows)]
    if server_only {
        unsafe {
            AttachConsole(0xFFFFFFFF); // ATTACH_PARENT_PROCESS
        }
    }

    // Create session manager on main thread to ensure clean lifecycle management
    let session_manager = Arc::new(SessionManager::new());
    let session_manager_for_server = session_manager.clone();
    let session_manager_for_events = session_manager.clone();
    let session_manager_for_sig = session_manager.clone();

    let tunnel_supervisor = reverse_tunnel::ReverseTunnelSupervisor::new();
    let tunnel_for_server = tunnel_supervisor.clone();
    let tunnel_for_sig = tunnel_supervisor.clone();
    let tunnel_for_ctrlc = tunnel_supervisor.clone();
    let tunnel_for_events = tunnel_supervisor.clone();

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

    // Start background Tokio runtime for ConPTY engine and Axum server
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().expect("Failed to create Tokio runtime");
        rt.block_on(async move {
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

            // Screen captures are personal data. Apply the retention policy on
            // startup so the gallery cannot grow without bound when nobody
            // opens the cleanup screen.
            {
                let captures_manager = session_manager_for_server.clone();
                tokio::task::spawn_blocking(move || {
                    match crate::session::capture_retention::apply_capture_retention(
                        &captures_manager,
                    ) {
                        Ok((deleted, freed)) if deleted > 0 => {
                            tracing::info!(
                                "Capture retention: removed {} file(s), freed {} byte(s)",
                                deleted,
                                freed
                            );
                        }
                        Ok(_) => {}
                        Err(e) => tracing::warn!("Capture retention sweep failed: {}", e),
                    }
                });
            }

            // LAN sharing is only meaningful when the socket is bound to an
            // address reachable from other machines.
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
            };

            let persisted_tunnel = session_manager_for_server
                .get_settings()
                .reverse_tunnel_enabled;
            if start_reverse_tunnel || persisted_tunnel {
                tunnel_for_server.set_enabled(true);
            }

            let router = create_router(state);
            // Bind to the address the user actually asked for: loopback by default,
            // 0.0.0.0 only with --lan / --host 0.0.0.0 / HOST=0.0.0.0.
            let addr = SocketAddr::new(host, port);
            match tokio::net::TcpListener::bind(addr).await {
                Ok(listener) => {
                    let _ = bind_tx.send(Ok(()));
                    // Start automatic background reverse SSH tunnels once the local API is bound.
                    tunnel_for_server.start(
                        session_manager_for_server,
                        port,
                        auth_token_for_server,
                    );
                    let make_service = router.into_make_service_with_connect_info::<SocketAddr>();
                    use axum::serve::ListenerExt;
                    let listener = listener.tap_io(|tcp_stream| {
                        let _ = tcp_stream.set_nodelay(true);
                    });
                    if let Err(e) = axum::serve(listener, make_service).await {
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

    // Wait for the HTTP listener to bind before launching the GUI so we never
    // attach a WebView (and inject window.__VERON_TOKEN__) into a foreign
    // process that already owns the port.
    match bind_rx.recv_timeout(std::time::Duration::from_secs(10)) {
        Ok(Ok(())) => {}
        Ok(Err(msg)) => {
            tunnel_supervisor.shutdown();
            session_manager.close_all();
            return Err(msg.into());
        }
        Err(_) => {
            tunnel_supervisor.shutdown();
            session_manager.close_all();
            return Err(format!("Timed out waiting for Veron HTTP server on port {}", port).into());
        }
    }

    if server_only {
        println!("Running in server-only / headless mode. Press Ctrl+C to exit.");
        if !auth_token.is_empty() {
            println!("Veron Security Token: {}", auth_token);
            println!(
                "Web Access URL      : http://localhost:{}?token={}",
                port, auth_token
            );
        }
        let rt_sig = tokio::runtime::Runtime::new().expect("Failed to create signal runtime");
        rt_sig.block_on(async move {
            tokio::signal::ctrl_c().await.ok();
            println!("\n[Shutdown] Terminating all session process trees...");
            tunnel_for_sig.shutdown();
            session_manager_for_sig.close_all();
            println!("[Shutdown] Clean exit complete.");
            std::process::exit(0);
        });
        return Ok(());
    }

    // Handle Ctrl+C in native desktop mode (e.g. when launched from terminal) to prevent zombie processes
    let session_manager_for_ctrlc = session_manager.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        if let Ok(rt) = rt {
            rt.block_on(async {
                if tokio::signal::ctrl_c().await.is_ok() {
                    println!(
                        "\n[Shutdown] Ctrl+C received: terminating all terminal process trees..."
                    );
                    tunnel_for_ctrlc.shutdown();
                    session_manager_for_ctrlc.close_all();
                    println!("[Shutdown] All processes closed cleanly.");
                    std::process::exit(0);
                }
            });
        }
    });

    // Launch Native Windows Desktop Window
    let event_loop = match event_loop {
        Some(el) => el,
        None => return Ok(()),
    };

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

    let app_url = format!("http://localhost:{}", port);
    let mut webview_builder = WebViewBuilder::new().with_url(&app_url);
    if !auth_token.is_empty() {
        // Serialise the token as a JSON string literal and strictly scope
        // injection to our own local Veron origin so external navigation can
        // never read window.__VERON_TOKEN__.
        let token_literal =
            serde_json::to_string(&auth_token).unwrap_or_else(|_| "\"\"".to_string());
        let init_script = format!(
            "(function(){{if(window.location.origin==='http://localhost:{port}'||window.location.origin==='http://127.0.0.1:{port}'){{window.__VERON_TOKEN__={tok};}}}})();",
            port = port,
            tok = token_literal
        );
        webview_builder = webview_builder.with_initialization_script(&init_script);
    }
    let ipc_proxy = browser_proxy.clone();
    let _webview = webview_builder
        .with_ipc_handler(move |req| {
            let action = match req.body().as_str() {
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
        .build(&window)?;

    struct ChildBrowserSession {
        webview: wry::WebView,
        server_id: Option<String>,
        proxy_port: Option<u16>,
        fingerprint: Option<browser::BrowserFingerprint>,
    }

    let mut child_session: Option<ChildBrowserSession> = None;
    // The layout of the state owns the profiles of the browser.
    let veron_paths = session_manager_for_events.paths().clone();

    let browser_state_for_events = browser_state.clone();
    let browser_proxy_for_events = browser_proxy.clone();

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::UserEvent(browser_event) => match browser_event {
                BrowserEvent::Show {
                    url,
                    bounds,
                    server_id,
                    proxy_port,
                    fingerprint,
                } => {
                    let rect: wry::Rect = bounds.into();
                    let needs_recreate = match &child_session {
                        Some(s) => {
                            s.server_id != server_id
                                || s.proxy_port != proxy_port
                                || s.fingerprint != fingerprint
                        }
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
                        if let Some(ref fp) = fingerprint {
                            if fp.enabled {
                                init_script.push('\n');
                                init_script.push_str(&crate::browser::build_native_stealth_script(fp));
                            } else if crate::browser::webrtc_shield_enabled(fp) {
                                // Hardware spoofing is off, but the WebRTC leak
                                // shield must still be applied.
                                init_script.push('\n');
                                init_script.push_str(&crate::browser::build_webrtc_shield_script());
                            }
                        }

                        let mut builder = wry::WebViewBuilder::new_with_web_context(&mut web_context)
                            .with_bounds(rect)
                            .with_visible(true)
                            .with_url(&url)
                            .with_initialization_script(&init_script);

                        if let Some(port) = proxy_port {
                            builder = builder.with_proxy_config(wry::ProxyConfig::Socks5(wry::ProxyEndpoint {
                                host: "127.0.0.1".into(),
                                port: port.to_string(),
                            }));
                        }

                        let state_clone = browser_state_for_events.clone();
                        let page_loaded_proxy = browser_proxy_for_events.clone();
                        builder = builder.with_on_page_load_handler(move |ev, page_url| {
                            match ev {
                                wry::PageLoadEvent::Finished => {
                                    {
                                        let mut lock = state_clone.write();
                                        lock.current_url = page_url;
                                        lock.is_loading = false;
                                    }
                                    // A navigation replaces the document, so
                                    // the zoom has to be applied again.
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
                        builder = builder.with_document_title_changed_handler(move |title| {
                            let mut lock = state_clone2.write();
                            lock.title = title;
                        });

                        // The downloads land in `.veron/downloads/` so the user
                        // can find them: WebView2 would drop them into the
                        // system download folder, where the app has no
                        // pointer to them.
                        let downloads_dir = session_manager_for_events.get_downloads_dir();
                        builder = builder.with_download_started_handler(
                            move |url: String, dest_path: &mut std::path::PathBuf| {
                                *dest_path = browser::download_target(&downloads_dir, &url, dest_path);
                                true
                            },
                        );

                        match builder.build_as_child(&window) {
                            Ok(wv) => {
                                let can_back = wv.can_go_back().unwrap_or(false);
                                let can_fwd = wv.can_go_forward().unwrap_or(false);
                                let mut lock = browser_state_for_events.write();
                                lock.is_visible = true;
                                lock.current_url = url.clone();
                                lock.can_go_back = can_back;
                                lock.can_go_forward = can_fwd;
                                lock.server_id = server_id.clone();

                                child_session = Some(ChildBrowserSession {
                                    webview: wv,
                                    server_id,
                                    proxy_port,
                                    fingerprint,
                                });
                            }
                            Err(err) => {
                                tracing::error!("Failed to create native child WebView: {}", err);
                            }
                        }
                    } else if let Some(ref mut session) = child_session {
                        let _ = session.webview.set_bounds(rect);
                        let _ = session.webview.set_visible(true);
                        let _ = session.webview.load_url(&url);
                        let can_back = session.webview.can_go_back().unwrap_or(false);
                        let can_fwd = session.webview.can_go_forward().unwrap_or(false);
                        let mut lock = browser_state_for_events.write();
                        lock.is_visible = true;
                        lock.current_url = url;
                        lock.can_go_back = can_back;
                        lock.can_go_forward = can_fwd;
                    }
                }
                BrowserEvent::Hide => {
                    if let Some(ref mut session) = child_session {
                        let _ = session.webview.set_visible(false);
                        let mut lock = browser_state_for_events.write();
                        lock.is_visible = false;
                    }
                }
                BrowserEvent::SetBounds { bounds } => {
                    if let Some(ref mut session) = child_session {
                        let _ = session.webview.set_bounds(bounds.into());
                    }
                }
                BrowserEvent::Navigate {
                    url,
                    server_id,
                    proxy_port,
                    fingerprint,
                } => {
                    let needs_recreate = match &child_session {
                        Some(s) => {
                            s.server_id != server_id
                                || s.proxy_port != proxy_port
                                || s.fingerprint != fingerprint
                        }
                        None => true,
                    };
                    if needs_recreate {
                        let bounds = match &child_session {
                            Some(s) => {
                                if let Ok(b) = s.webview.bounds() {
                                    let pos = b.position.to_logical::<f64>(1.0);
                                    let sz = b.size.to_logical::<f64>(1.0);
                                    RectDto {
                                        x: pos.x,
                                        y: pos.y,
                                        width: sz.width,
                                        height: sz.height,
                                    }
                                } else {
                                    RectDto {
                                        x: 0.0,
                                        y: 0.0,
                                        width: 600.0,
                                        height: 600.0,
                                    }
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
                                fingerprint,
                            });
                        }
                    } else if let Some(ref mut session) = child_session {
                        let _ = session.webview.load_url(&url);
                        let can_back = session.webview.can_go_back().unwrap_or(false);
                        let can_fwd = session.webview.can_go_forward().unwrap_or(false);
                        let mut lock = browser_state_for_events.write();
                        lock.current_url = url;
                        lock.can_go_back = can_back;
                        lock.can_go_forward = can_fwd;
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
                        let mut lock = browser_state_for_events.write();
                        lock.can_go_back = can_back;
                        lock.can_go_forward = can_fwd;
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
                            println!(
                                "\n[Shutdown] Window closed: terminating all terminal process trees..."
                            );
                            tunnel_for_events.shutdown();
                            session_manager_for_events.close_all();
                            println!("[Shutdown] All processes closed cleanly.");
                            *control_flow = ControlFlow::Exit;
                        }
                    }
                },
                BrowserEvent::TrayShow => {
                    window.set_visible(true);
                    window.set_minimized(false);
                    window.set_focus();
                }
                BrowserEvent::TrayQuit => {
                    println!(
                        "\n[Shutdown] Quit requested from tray: terminating all terminal process trees..."
                    );
                    tunnel_for_events.shutdown();
                    session_manager_for_events.close_all();
                    println!("[Shutdown] All processes closed cleanly.");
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
                    println!("\n[Shutdown] Window closed: terminating all terminal process trees...");
                    tunnel_for_events.shutdown();
                    session_manager_for_events.close_all();
                    println!("[Shutdown] All processes closed cleanly.");
                    *control_flow = ControlFlow::Exit;
                }
            }
            _ => {}
        }
    });
}
