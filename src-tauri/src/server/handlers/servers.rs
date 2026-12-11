use crate::captures::{RemoteCapturesClearResult, RemoteCapturesSyncResult};
use crate::server::{AppState, VeronError};
use crate::session::SessionInfo;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use serde::Deserialize;

#[derive(Debug, Deserialize, Default)]
pub struct ConnectServerPayload {
    #[serde(default)]
    pub workspace_id: Option<String>,
    #[serde(default)]
    pub cmd: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub rows: Option<u16>,
    #[serde(default)]
    pub cols: Option<u16>,
}

#[derive(Debug, Deserialize, Default)]
pub struct SetupKeyPayload {
    #[serde(default)]
    pub workspace_id: Option<String>,
}

pub async fn get_servers_handler(State(state): State<AppState>) -> impl IntoResponse {
    let servers = state.manager.get_servers();
    Json(servers).into_response()
}

pub async fn save_server_handler(
    State(state): State<AppState>,
    Json(server): Json<crate::session::RemoteServer>,
) -> Result<Json<crate::session::RemoteServer>, VeronError> {
    crate::ssh::SshOptions::validate_server(&server).map_err(VeronError::bad_request)?;
    let saved = state.manager.save_server(server);
    Ok(Json(saved))
}

pub async fn delete_server_handler(
    Path(id): Path<String>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let success = state.manager.delete_server(&id);
    Json(serde_json::json!({ "success": success })).into_response()
}

pub async fn build_session_ssh_command(
    state: &AppState,
    server: &crate::session::RemoteServer,
    custom_cmd: Option<&str>,
    exclude_session_id: Option<&str>,
) -> String {
    let remote_reverse_port = if !server.reverse_tunnel {
        None
    } else {
        let already_active = state.tunnel_supervisor.is_server_active(&server.id)
            || state.manager.list_sessions().into_iter().any(|s| {
                s.is_alive
                    && s.server_id.as_deref() == Some(server.id.as_str())
                    && Some(s.id.as_str()) != exclude_session_id
            });
        if already_active {
            None
        } else {
            let preferred_port = server.reverse_port.unwrap_or(crate::server::DEFAULT_PORT);
            let srv_clone = server.clone();
            let tok_opt = if state.auth_token.trim().is_empty() {
                None
            } else {
                Some(state.auth_token.trim().to_string())
            };
            let chosen = tokio::task::spawn_blocking(move || {
                crate::reverse_tunnel::prepare_remote_tunnel(
                    &srv_clone,
                    tok_opt.as_deref(),
                    preferred_port,
                )
            })
            .await
            .unwrap_or(preferred_port);
            Some(chosen)
        }
    };

    state.manager.build_ssh_command_for_session(
        server,
        custom_cmd,
        Some(state.port),
        Some(&state.auth_token),
        remote_reverse_port,
    )
}

pub async fn connect_server_handler(
    Path(id): Path<String>,
    State(state): State<AppState>,
    Json(payload): Json<Option<ConnectServerPayload>>,
) -> Result<(StatusCode, Json<SessionInfo>), VeronError> {
    let server = state
        .manager
        .get_server(&id)
        .ok_or_else(|| VeronError::not_found("Server not found"))?;

    let p = payload.unwrap_or_default();
    let ssh_cmd = build_session_ssh_command(&state, &server, p.cmd.as_deref(), None).await;
    let session_name = p.name.unwrap_or_else(|| format!("[SSH] {}", server.name));
    let rows = p.rows.unwrap_or(30);
    let cols = p.cols.unwrap_or(120);

    let session_info = state
        .manager
        .create_session(
            Some(ssh_cmd),
            None,
            Some(session_name),
            p.workspace_id,
            None,
            Some(server.id.clone()),
            None,
            rows,
            cols,
        )
        .map_err(|err| VeronError::internal(err.to_string()))?;

    let sm = state.manager.clone();
    let srv_clone = server.clone();
    tokio::spawn(async move {
        let _ = tokio::task::spawn_blocking(move || {
            if let Ok(res) = sm.sync_remote_captures(&srv_clone) {
                if res.synced_count > 0 {
                    tracing::info!(
                        "[CapturesSync] Auto-synced {} captures ({} bytes) from {}",
                        res.synced_count,
                        res.total_bytes,
                        res.server_name
                    );
                }
            }
        })
        .await;
    });

    Ok((StatusCode::CREATED, Json(session_info)))
}

pub async fn sync_server_captures_handler(
    Path(id): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<RemoteCapturesSyncResult>, VeronError> {
    let server = state
        .manager
        .get_server(&id)
        .ok_or_else(|| VeronError::not_found("Server not found"))?;

    let sm = state.manager.clone();
    let result = tokio::task::spawn_blocking(move || sm.sync_remote_captures(&server))
        .await
        .map_err(|e| VeronError::internal(e.to_string()))?
        .map_err(VeronError::internal)?;

    Ok(Json(result))
}

#[derive(Debug, Deserialize, Default)]
pub struct ClearCapturesQuery {
    #[serde(default)]
    pub filename: Option<String>,
}

pub async fn clear_server_captures_handler(
    Path(id): Path<String>,
    Query(query): Query<ClearCapturesQuery>,
    State(state): State<AppState>,
) -> Result<Json<RemoteCapturesClearResult>, VeronError> {
    let server = state
        .manager
        .get_server(&id)
        .ok_or_else(|| VeronError::not_found("Server not found"))?;

    let sm = state.manager.clone();
    let filename = query.filename;
    let result =
        tokio::task::spawn_blocking(move || sm.clear_remote_captures(&server, filename.as_deref()))
            .await
            .map_err(|e| VeronError::internal(e.to_string()))?
            .map_err(VeronError::internal)?;

    Ok(Json(result))
}

pub async fn get_ssh_public_key_handler() -> Result<Json<serde_json::Value>, VeronError> {
    let (priv_path, pub_key) =
        crate::session::ensure_veron_ssh_key().map_err(VeronError::internal)?;
    Ok(Json(serde_json::json!({
        "key_path": crate::session::normalize_ssh_path(&priv_path),
        "public_key": pub_key
    })))
}

pub async fn setup_server_key_handler(
    Path(id): Path<String>,
    State(state): State<AppState>,
    Json(payload): Json<Option<SetupKeyPayload>>,
) -> Result<(StatusCode, Json<SessionInfo>), VeronError> {
    let mut server = state
        .manager
        .get_server(&id)
        .ok_or_else(|| VeronError::not_found("Server not found"))?;

    let (priv_path, pub_key) = crate::session::ensure_veron_ssh_key()
        .map_err(|err| VeronError::internal(format!("Failed to ensure SSH key: {}", err)))?;

    // Update server's key_path in configuration using forward slashes so OpenSSH and shlex never mangle it
    server.key_path = Some(crate::session::normalize_ssh_path(&priv_path));
    state.manager.save_server(server.clone());

    let p = payload.unwrap_or_default();

    // Remote bootstrap command:
    // 1. mkdir -p ~/.ssh with chmod 700
    // 2. append public key to authorized_keys and dedup with sort -u
    // 3. chmod 600 ~/.ssh/authorized_keys
    // 4. print clear colored confirmation message
    // 5. exec bash -l for interactive shell
    let safe_pub_key = pub_key.trim().replace('\'', "'\\''");
    let setup_cmd = crate::ssh::SshOptions {
        allocate_pty: true,
        ..Default::default()
    }
    .shell_command(
        &server,
        &format!(
            "mkdir -p ~/.ssh && chmod 700 ~/.ssh && echo '{}' >> ~/.ssh/authorized_keys && sort -u -o ~/.ssh/authorized_keys ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys && printf '\\n\\033[1;32m[VERON] SSH key installed to ~/.ssh/authorized_keys!\\033[0m\\n\\033[1;33mPasswordless connection is now ready.\\033[0m\\n\\n' && exec bash -l",
            safe_pub_key
        ),
    );

    let session_name = format!("[KEY SETUP] {}", server.name);

    let session_info = state
        .manager
        .create_session(
            Some(setup_cmd),
            None,
            Some(session_name),
            p.workspace_id,
            None,
            Some(server.id.clone()),
            None,
            30,
            120,
        )
        .map_err(|err| VeronError::internal(err.to_string()))?;

    Ok((StatusCode::CREATED, Json(session_info)))
}
