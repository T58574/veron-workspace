use crate::server::{AppState, VeronError};
use axum::{extract::State, Json};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tracing::info;

#[derive(Debug, Deserialize)]
pub struct OpenBrowserPayload {
    pub url: Option<String>,
    pub server_id: Option<String>,
    /// A SOCKS5 proxy of the user, when the traffic does not go through a
    /// tunnel of Veron.
    #[serde(default)]
    pub proxy_port: Option<u16>,
}

#[derive(Debug, Serialize)]
pub struct OpenBrowserResponse {
    pub success: bool,
    pub routed_via: String,
    pub proxy_port: Option<u16>,
    pub url: String,
}

struct TunnelState {
    port: u16,
    child: std::process::Child,
}

type TunnelMap = Arc<Mutex<HashMap<String, TunnelState>>>;

static TUNNEL_POOL: OnceLock<TunnelMap> = OnceLock::new();

fn get_tunnel_pool() -> &'static TunnelMap {
    TUNNEL_POOL.get_or_init(|| Arc::new(Mutex::new(HashMap::new())))
}

fn get_available_port() -> Option<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").ok()?;
    let port = listener.local_addr().ok()?.port();
    drop(listener);
    Some(port)
}

fn kill_child_process(child: &mut std::process::Child) {
    #[cfg(target_os = "windows")]
    {
        let pid = child.id();
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(crate::pty::CREATE_NO_WINDOW)
            .output();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = child.kill();
    }
}

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

pub(crate) async fn ensure_socks_tunnel(
    server: crate::session::RemoteServer,
) -> Result<u16, String> {
    tokio::task::spawn_blocking(move || ensure_socks_tunnel_blocking(&server))
        .await
        .map_err(|e| format!("Tunnel task failed: {}", e))?
}

fn ensure_socks_tunnel_blocking(server: &crate::session::RemoteServer) -> Result<u16, String> {
    // 1. Check existing tunnel under a short-lived lock; drop the lock before
    // spawning or polling so concurrent requests for other servers are not blocked.
    {
        let mut pool = get_tunnel_pool().lock();
        if let Some(entry) = pool.get_mut(&server.id) {
            let is_running = matches!(entry.child.try_wait(), Ok(None));
            let addr: Result<std::net::SocketAddr, _> = format!("127.0.0.1:{}", entry.port).parse();
            let is_port_responsive = addr
                .map(|a| TcpStream::connect_timeout(&a, Duration::from_millis(30)).is_ok())
                .unwrap_or(false);

            if is_running && is_port_responsive {
                return Ok(entry.port);
            } else {
                kill_child_process(&mut entry.child);
                pool.remove(&server.id);
            }
        }
    }

    // 2. Allocate an available local port for SOCKS5 forwarding
    let local_port = get_available_port()
        .ok_or_else(|| "Failed to allocate free local port for SOCKS5 proxy".to_string())?;

    let ssh_port = if server.port == 0 {
        crate::session::types::default_ssh_port()
    } else {
        server.port
    };

    // SOCKS5 forward only (-N). Keepalives keep the tunnel alive while idle,
    // and ExitOnForwardFailure makes a rejected forward fail fast.
    //
    // `-N` and `-D` MUST be part of `extra_args`: OpenSSH does not permute
    // arguments, so a flag placed after the destination host is executed as
    // the remote command instead of being parsed as an option.
    let mut resolved = server.clone();
    resolved.port = ssh_port;
    let mut cmd = crate::ssh::SshOptions::socks_forward(local_port).base_command(&resolved);
    cmd.stdout(std::process::Stdio::null());
    cmd.stderr(std::process::Stdio::null());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn SSH SOCKS5 tunnel: {}", e))?;

    // Actively poll until the SOCKS5 port is accepting TCP connections or child exits
    let addr: std::net::SocketAddr = match format!("127.0.0.1:{}", local_port).parse() {
        Ok(a) => a,
        Err(e) => {
            kill_child_process(&mut child);
            return Err(format!("Invalid socket address: {}", e));
        }
    };

    let start = std::time::Instant::now();
    let timeout = Duration::from_secs(5);
    let mut ready = false;

    while start.elapsed() < timeout {
        match child.try_wait() {
            Ok(Some(status)) => {
                kill_child_process(&mut child);
                return Err(format!(
                    "SSH tunnel exited prematurely with status {} (verify host, port, or key auth)",
                    status
                ));
            }
            Err(e) => {
                kill_child_process(&mut child);
                return Err(format!("Failed to query SSH process status: {}", e));
            }
            Ok(None) => {}
        }

        if TcpStream::connect_timeout(&addr, Duration::from_millis(50)).is_ok() {
            ready = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }

    if !ready {
        kill_child_process(&mut child);
        return Err(format!(
            "SSH SOCKS5 tunnel timed out waiting for local port {}",
            local_port
        ));
    }

    // 3. Re-acquire the lock only to register the ready tunnel. If another caller
    // established one for the same server in the meantime, reuse it and drop ours.
    let mut pool = get_tunnel_pool().lock();
    if let Some(existing) = pool.get_mut(&server.id) {
        if matches!(existing.child.try_wait(), Ok(None)) {
            kill_child_process(&mut child);
            return Ok(existing.port);
        }
        kill_child_process(&mut existing.child);
    }

    info!(
        "[Browser] Established SSH SOCKS5 tunnel for server {} on port {}",
        server.name, local_port
    );

    pool.insert(
        server.id.clone(),
        TunnelState {
            port: local_port,
            child,
        },
    );
    Ok(local_port)
}

pub fn close_all_browser_tunnels() {
    let mut pool = get_tunnel_pool().lock();
    if !pool.is_empty() {
        info!(
            "[Browser] Closing all {} active SSH SOCKS5 tunnels...",
            pool.len()
        );
        for (sid, mut tunnel) in pool.drain() {
            kill_child_process(&mut tunnel.child);
            info!(
                "[Browser] Closed tunnel for server {} on port {}",
                sid, tunnel.port
            );
        }
    }
}

pub fn launch_chromium_browser(
    url: &str,
    proxy_port: Option<u16>,
    _server_id: Option<&str>,
    _paths: &crate::session::paths::VeronPaths,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        // The profile of the machine: one per machine, and the same one the
        // built-in browser uses.
        let profile_dir = _paths.browser_profile(_server_id);
        let _ = std::fs::create_dir_all(&profile_dir);

        let candidates = [
            "msedge.exe",
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
            "chrome.exe",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
            "brave.exe",
        ];

        let mut launched = false;
        for bin in &candidates {
            let mut cmd = std::process::Command::new(bin);
            if let Some(port) = proxy_port {
                cmd.arg(format!("--proxy-server=socks5://127.0.0.1:{}", port));
                cmd.arg(format!("--user-data-dir={}", profile_dir.display()));
                cmd.arg("--force-webrtc-ip-handling-policy=disable_non_proxied_udp");
                cmd.arg("--no-first-run");
                cmd.arg("--no-default-browser-check");
            }
            cmd.arg(url);
            cmd.creation_flags(crate::pty::CREATE_NO_WINDOW); // CREATE_NO_WINDOW for launcher process

            if cmd.spawn().is_ok() {
                launched = true;
                break;
            }
        }

        if !launched {
            crate::ports::open_browser_url(url)?;
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        let candidates = [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
        ];
        let mut launched = false;
        for bin in &candidates {
            if std::path::Path::new(bin).exists() {
                let mut cmd = std::process::Command::new(bin);
                if let Some(port) = proxy_port {
                    cmd.arg(format!("--proxy-server=socks5://127.0.0.1:{}", port));
                    cmd.arg("--force-webrtc-ip-handling-policy=disable_non_proxied_udp");
                    cmd.arg("--no-first-run");
                    cmd.arg("--no-default-browser-check");
                }
                cmd.arg(url);
                if cmd.spawn().is_ok() {
                    launched = true;
                    break;
                }
            }
        }
        if !launched {
            crate::ports::open_browser_url(url)?;
        }
        Ok(())
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        let candidates = [
            "google-chrome",
            "google-chrome-stable",
            "chromium",
            "chromium-browser",
            "microsoft-edge",
            "microsoft-edge-stable",
            "brave-browser",
        ];
        let mut launched = false;
        for bin in &candidates {
            let mut cmd = std::process::Command::new(bin);
            if let Some(port) = proxy_port {
                cmd.arg(format!("--proxy-server=socks5://127.0.0.1:{}", port));
                cmd.arg("--force-webrtc-ip-handling-policy=disable_non_proxied_udp");
                cmd.arg("--no-first-run");
                cmd.arg("--no-default-browser-check");
            }
            cmd.arg(url);
            if cmd.spawn().is_ok() {
                launched = true;
                break;
            }
        }
        if !launched {
            crate::ports::open_browser_url(url)?;
        }
        Ok(())
    }
}

pub fn normalize_browser_url(raw: Option<&str>) -> Result<String, VeronError> {
    let trimmed = raw.unwrap_or_default().trim();

    let target_url = if trimmed.is_empty() {
        "https://www.google.com".to_string()
    } else if !trimmed.contains("://") {
        if trimmed.starts_with("localhost") || trimmed.starts_with("127.0.0.1") {
            format!("http://{}", trimmed)
        } else {
            format!("https://{}", trimmed)
        }
    } else {
        trimmed.to_string()
    };

    if !target_url.starts_with("http://") && !target_url.starts_with("https://") {
        return Err(VeronError::bad_request(
            "Only http:// and https:// URLs are supported",
        ));
    }

    Ok(target_url)
}

pub async fn open_browser_handler(
    State(state): State<AppState>,
    Json(payload): Json<OpenBrowserPayload>,
) -> Result<Json<OpenBrowserResponse>, VeronError> {
    let target_url = normalize_browser_url(payload.url.as_deref())?;

    let sid_opt = payload.server_id.as_deref().filter(|s| !s.is_empty());
    let (proxy_port, routed_via) = if let Some(port) = payload.proxy_port {
        // The proxy of the user: the traffic only has to be pointed at it.
        (Some(port), format!("socks5://127.0.0.1:{}", port))
    } else if let Some(sid) = sid_opt {
        if let Some(srv) = state.manager.get_server(sid) {
            let srv_name = srv.name.clone();
            match ensure_socks_tunnel(srv).await {
                Ok(port) => (Some(port), srv_name),
                Err(err) => {
                    return Err(VeronError::bad_gateway(format!(
                        "Failed to establish SOCKS5 tunnel to {}: {}",
                        srv_name, err
                    )));
                }
            }
        } else {
            (None, "direct".to_string())
        }
    } else {
        (None, "direct".to_string())
    };

    if let Err(err) =
        launch_chromium_browser(&target_url, proxy_port, sid_opt, state.manager.paths())
    {
        return Err(VeronError::internal(format!(
            "Failed to launch companion browser: {}",
            err
        )));
    }

    Ok(Json(OpenBrowserResponse {
        success: true,
        routed_via,
        proxy_port,
        url: target_url,
    }))
}
