use crate::server::network::{get_network_interfaces, SystemInfo};
use crate::server::AppState;
use axum::{extract::State, http::StatusCode, Json};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct SetActivePayload {
    pub workspace_id: Option<String>,
    pub session_id: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateSettingsPayload {
    #[serde(default)]
    pub default_cwd: Option<String>,
    #[serde(default)]
    pub theme_id: Option<String>,
    #[serde(default)]
    pub theme_mode: Option<String>,
    #[serde(default)]
    pub custom_accent: Option<String>,
}

pub async fn get_system_info(State(state): State<AppState>) -> Json<SystemInfo> {
    let (ip, interfaces) = get_network_interfaces();
    let lan_url = format!("http://{}:{}", ip, state.port);

    let hostname = hostname::get()
        .map(|h| h.to_string_lossy().to_string())
        .unwrap_or_else(|_| "localhost".to_string());

    let mut shells = Vec::new();
    if cfg!(target_os = "windows") {
        shells.push(crate::server::network::ShellOption {
            name: "PowerShell".into(),
            cmd: "powershell.exe".into(),
            icon: "powershell".into(),
        });
        shells.push(crate::server::network::ShellOption {
            name: "Command Prompt".into(),
            cmd: "cmd.exe".into(),
            icon: "cmd".into(),
        });

        if which::which("pwsh.exe").is_ok() {
            shells.push(crate::server::network::ShellOption {
                name: "PowerShell 7".into(),
                cmd: "pwsh.exe".into(),
                icon: "powershell".into(),
            });
        }

        if which::which("wsl.exe").is_ok() {
            shells.push(crate::server::network::ShellOption {
                name: "WSL (Linux)".into(),
                cmd: "wsl.exe".into(),
                icon: "linux".into(),
            });
        }

        let git_bash_path = "C:\\Program Files\\Git\\bin\\bash.exe";
        if std::path::Path::new(git_bash_path).exists() {
            shells.push(crate::server::network::ShellOption {
                name: "Git Bash".into(),
                cmd: git_bash_path.into(),
                icon: "git".into(),
            });
        }
    } else {
        if which::which("bash").is_ok() {
            shells.push(crate::server::network::ShellOption {
                name: "Bash".into(),
                cmd: "bash".into(),
                icon: "terminal".into(),
            });
        }
        if which::which("zsh").is_ok() {
            shells.push(crate::server::network::ShellOption {
                name: "Zsh".into(),
                cmd: "zsh".into(),
                icon: "terminal".into(),
            });
        }
        if which::which("fish").is_ok() {
            shells.push(crate::server::network::ShellOption {
                name: "Fish".into(),
                cmd: "fish".into(),
                icon: "terminal".into(),
            });
        }
        if shells.is_empty() {
            shells.push(crate::server::network::ShellOption {
                name: "Shell".into(),
                cmd: "sh".into(),
                icon: "terminal".into(),
            });
        }
    }

    let active_state = state.manager.get_active_state();

    Json(SystemInfo {
        local_ip: ip,
        port: state.port,
        lan_url,
        hostname,
        available_shells: shells,
        interfaces,
        active_workspace_id: active_state.workspace_id,
        active_session_id: active_state.session_id,
    })
}

pub async fn get_active_state(
    State(state): State<AppState>,
) -> Result<Json<crate::session::ActiveState>, StatusCode> {
    Ok(Json(state.manager.get_active_state()))
}

pub async fn set_active_state(
    State(state): State<AppState>,
    Json(payload): Json<SetActivePayload>,
) -> Result<StatusCode, StatusCode> {
    state
        .manager
        .set_active_state(payload.workspace_id, payload.session_id);
    Ok(StatusCode::OK)
}

pub async fn get_settings_handler(
    State(state): State<AppState>,
) -> Result<Json<crate::session::VeronSettings>, StatusCode> {
    Ok(Json(state.manager.get_settings()))
}

pub async fn update_settings_handler(
    State(state): State<AppState>,
    Json(payload): Json<UpdateSettingsPayload>,
) -> Result<Json<crate::session::VeronSettings>, (StatusCode, String)> {
    let mut current_settings = state.manager.get_settings();
    if let Some(cwd) = payload.default_cwd {
        let trimmed = cwd.trim().to_string();
        current_settings.default_cwd = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
    }
    if let Some(tid) = payload.theme_id {
        let trimmed = tid.trim().to_string();
        current_settings.theme_id = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
    }
    if let Some(tmode) = payload.theme_mode {
        let trimmed = tmode.trim().to_string();
        current_settings.theme_mode = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
    }
    if let Some(custom) = payload.custom_accent {
        let trimmed = custom.trim().to_string();
        current_settings.custom_accent = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
    }
    let updated = state.manager.update_settings(current_settings);
    Ok(Json(updated))
}

#[derive(serde::Serialize)]
pub struct LanStateResponse {
    pub enabled: bool,
    pub ip: String,
    pub port: u16,
    pub lan_url: String,
    /// False when the server is bound to a loopback address and therefore
    /// cannot be reached from the network at all.
    pub lan_capable: bool,
    /// The address the HTTP server is bound to.
    pub bind_host: String,
}

fn lan_state_payload(state: &AppState) -> LanStateResponse {
    let enabled = state.lan_enabled.load(std::sync::atomic::Ordering::Relaxed);
    let (ip, _) = get_network_interfaces();
    let lan_url = format!("http://{}:{}", ip, state.port);
    LanStateResponse {
        enabled,
        ip,
        port: state.port,
        lan_url,
        lan_capable: state.is_lan_capable(),
        bind_host: state.bind_addr.to_string(),
    }
}

pub async fn get_lan_handler(State(state): State<AppState>) -> Json<LanStateResponse> {
    Json(lan_state_payload(&state))
}

pub async fn toggle_lan_handler(
    State(state): State<AppState>,
) -> Result<Json<LanStateResponse>, (StatusCode, String)> {
    let current = state.lan_enabled.load(std::sync::atomic::Ordering::Relaxed);
    let next = !current;

    if state.bind_addr.is_loopback() {
        if next {
            if let Some(prev_tx) = state.lan_shutdown.lock().take() {
                let _ = prev_tx.send(true);
            }

            let (primary_ip, interfaces) = get_network_interfaces();
            let mut ips: Vec<std::net::Ipv4Addr> = Vec::new();
            for iface in interfaces {
                if let Ok(ip) = iface.ip.parse::<std::net::Ipv4Addr>() {
                    if !ip.is_loopback() && !ip.is_unspecified() && !ips.contains(&ip) {
                        ips.push(ip);
                    }
                }
            }
            if ips.is_empty() {
                if let Ok(ip) = primary_ip.parse::<std::net::Ipv4Addr>() {
                    if !ip.is_loopback() && !ip.is_unspecified() {
                        ips.push(ip);
                    }
                }
            }

            if ips.is_empty() {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "No active Wi-Fi/LAN network interface found to share Veron.".to_string(),
                ));
            }

            let (tx, rx) = tokio::sync::watch::channel(false);
            let mut bound_addrs = Vec::new();
            for ip in ips {
                let addr = std::net::SocketAddr::new(std::net::IpAddr::V4(ip), state.port);
                match tokio::net::TcpListener::bind(addr).await {
                    Ok(listener) => {
                        let router = crate::server::create_router(state.clone());
                        let make_service =
                            router.into_make_service_with_connect_info::<std::net::SocketAddr>();
                        let mut rx_c = rx.clone();
                        tokio::spawn(async move {
                            let shutdown = async move {
                                while !*rx_c.borrow() {
                                    if rx_c.changed().await.is_err() {
                                        break;
                                    }
                                }
                            };
                            use axum::serve::ListenerExt;
                            let listener = listener.tap_io(|tcp_stream| {
                                let _ = tcp_stream.set_nodelay(true);
                            });
                            if let Err(e) = axum::serve(listener, make_service)
                                .with_graceful_shutdown(shutdown)
                                .await
                            {
                                tracing::warn!("[LAN Sharing] Listener on {} stopped: {}", addr, e);
                            }
                        });
                        bound_addrs.push(addr);
                    }
                    Err(e) => {
                        tracing::debug!("[LAN Sharing] Skipping {}: {}", addr, e);
                    }
                }
            }

            if bound_addrs.is_empty() {
                return Err((
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!(
                        "Failed to bind LAN listener on port {} for any active interface.",
                        state.port
                    ),
                ));
            }

            *state.lan_shutdown.lock() = Some(tx);
            tracing::info!(
                "[LAN Sharing] Started dynamic Wi-Fi/LAN listeners on: {:?}",
                bound_addrs
            );
        } else if let Some(tx) = state.lan_shutdown.lock().take() {
            let _ = tx.send(true);
            tracing::info!("[LAN Sharing] Stopped dynamic Wi-Fi/LAN listeners");
        }
    }

    state
        .lan_enabled
        .store(next, std::sync::atomic::Ordering::Relaxed);
    tracing::info!(
        "[LAN Sharing] Switched on-demand Wi-Fi LAN access to: {}",
        next
    );
    Ok(Json(lan_state_payload(&state)))
}

#[derive(serde::Serialize)]
pub struct ReverseTunnelStateResponse {
    pub enabled: bool,
    pub active_count: usize,
    pub configured_count: usize,
}

fn reverse_tunnel_state_payload(state: &AppState) -> ReverseTunnelStateResponse {
    let configured_count = state
        .manager
        .get_servers()
        .into_iter()
        .filter(|s| s.reverse_tunnel)
        .count();
    ReverseTunnelStateResponse {
        enabled: state.tunnel_supervisor.is_enabled(),
        active_count: state.tunnel_supervisor.active_count(),
        configured_count,
    }
}

pub async fn get_reverse_tunnel_handler(
    State(state): State<AppState>,
) -> Json<ReverseTunnelStateResponse> {
    Json(reverse_tunnel_state_payload(&state))
}

pub async fn toggle_reverse_tunnel_handler(
    State(state): State<AppState>,
) -> Json<ReverseTunnelStateResponse> {
    let next = state.tunnel_supervisor.toggle();
    let mut settings = state.manager.get_settings();
    settings.reverse_tunnel_enabled = next;
    state.manager.update_settings(settings);
    tracing::info!(
        "[Reverse Tunnel] Switched on-demand reverse SSH tunnel to: {}",
        next
    );
    Json(reverse_tunnel_state_payload(&state))
}

pub async fn show_window_handler(State(state): State<AppState>) -> StatusCode {
    if let Some(ref proxy) = state.browser_proxy {
        let _ = proxy.send_event(crate::browser::BrowserEvent::TrayShow);
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    }
}
