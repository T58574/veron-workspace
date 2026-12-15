use crate::server::{AppState, VeronError};
use crate::session::SessionInfo;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Response,
    Json,
};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize)]
pub struct CreateSessionPayload {
    pub shell: Option<String>,
    pub cwd: Option<String>,
    pub name: Option<String>,
    pub workspace_id: Option<String>,
    pub init_cmd: Option<String>,
    pub server_id: Option<String>,
    pub rows: Option<u16>,
    pub cols: Option<u16>,
}

#[derive(Deserialize)]
pub struct ResizePayload {
    pub rows: u16,
    pub cols: u16,
}

#[derive(Deserialize)]
pub struct InputPayload {
    pub data: String,
}

#[derive(Deserialize)]
pub struct RenamePayload {
    pub name: String,
}

pub async fn list_sessions(
    State(state): State<AppState>,
) -> Result<Json<Vec<SessionInfo>>, StatusCode> {
    // The listing walks the process tree, which is a blocking syscall on
    // Windows. Running it on the async worker would stall every other
    // request for the duration of the system-wide process enumeration.
    let manager = state.manager.clone();
    let sessions = tokio::task::spawn_blocking(move || manager.list_sessions())
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(sessions))
}

pub async fn create_session(
    State(state): State<AppState>,
    Json(payload): Json<CreateSessionPayload>,
) -> Result<Json<SessionInfo>, VeronError> {
    let rows = payload.rows.unwrap_or(24);
    let cols = payload.cols.unwrap_or(80);

    state
        .manager
        .create_session(
            payload.shell,
            payload.cwd,
            payload.name,
            payload.workspace_id,
            payload.init_cmd,
            payload.server_id,
            None,
            rows,
            cols,
        )
        .map(Json)
        .map_err(|e| VeronError::internal(e.to_string()))
}

pub async fn close_session(State(state): State<AppState>, Path(id): Path<String>) -> StatusCode {
    let manager = state.manager.clone();
    match tokio::task::spawn_blocking(move || manager.close_session(&id)).await {
        Ok(true) => StatusCode::OK,
        _ => StatusCode::NOT_FOUND,
    }
}

/// Restarts the SSH process of a remote session that lost its connection.
///
/// The session id, the scrollback and the websocket stay the same, so the
/// window of the terminal is restored instead of being reopened somewhere
/// else. The server definition is read again, so a changed key or port is
/// picked up on the reconnect.
pub async fn reconnect_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<SessionInfo>, VeronError> {
    let session = state
        .manager
        .get_session(&id)
        .ok_or_else(|| VeronError::not_found("Session not found"))?;

    let server_id = session
        .server_id
        .clone()
        .ok_or_else(|| VeronError::bad_request("Only remote sessions can be reconnected"))?;

    let server = state
        .manager
        .get_server(&server_id)
        .ok_or_else(|| VeronError::not_found("Server not found"))?;

    let ssh_cmd = crate::server::handlers::servers::build_session_ssh_command(
        &state,
        &server,
        None,
        Some(&id),
    )
    .await;

    let manager = state.manager.clone();
    let info = tokio::task::spawn_blocking(move || manager.restart_session(&id, &ssh_cmd))
        .await
        .map_err(|e| VeronError::internal(e.to_string()))?
        .map_err(VeronError::internal)?;

    Ok(Json(info))
}

pub async fn rename_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<RenamePayload>,
) -> Result<StatusCode, VeronError> {
    if state.manager.rename_session(&id, &payload.name) {
        Ok(StatusCode::OK)
    } else {
        Err(VeronError::not_found("Session not found"))
    }
}

pub async fn resize_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<ResizePayload>,
) -> Result<StatusCode, VeronError> {
    state
        .manager
        .resize_session(&id, payload.rows, payload.cols)
        .map(|_| StatusCode::OK)
        .map_err(VeronError::bad_request)
}

pub async fn send_session_input(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<InputPayload>,
) -> Result<StatusCode, VeronError> {
    state
        .manager
        .write_input(&id, payload.data.as_bytes())
        .map(|_| StatusCode::OK)
        .map_err(VeronError::bad_request)
}

pub async fn dismiss_restored_command(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, VeronError> {
    if state.manager.clear_restored_command(&id) {
        Ok(StatusCode::OK)
    } else {
        Err(VeronError::not_found("Session not found"))
    }
}

pub async fn export_session_history(
    Query(params): Query<HashMap<String, String>>,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, VeronError> {
    let format = params.get("format").map(|s| s.as_str()).unwrap_or("text");
    let strip_ansi = format != "raw";

    if let Some((data, session_name)) = state.manager.get_session_history(&id, strip_ansi) {
        let timestamp = chrono::Local::now().format("%Y%m%d_%H%M%S");
        let safe_name = crate::session::sanitize_filename(&session_name);
        let ext = if strip_ansi { "log" } else { "raw.log" };
        let filename = format!("veron_{}_{}.{}", safe_name, timestamp, ext);

        let mut res = Response::new(axum::body::Body::from(data));
        *res.status_mut() = StatusCode::OK;
        res.headers_mut().insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("text/plain; charset=utf-8"),
        );
        if let Ok(cd) =
            axum::http::HeaderValue::from_str(&format!("attachment; filename=\"{}\"", filename))
        {
            res.headers_mut()
                .insert(axum::http::header::CONTENT_DISPOSITION, cd);
        }
        Ok(res)
    } else {
        Err(VeronError::not_found("Session not found"))
    }
}
