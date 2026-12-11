use crate::server::{AppState, VeronError};
use crate::session::Workspace;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct CreateWorkspacePayload {
    pub name: String,
    pub path: Option<String>,
    pub kind: Option<String>,
    pub branch: Option<String>,
}

#[derive(Deserialize)]
pub struct RenameWorkspacePayload {
    pub name: String,
}

pub async fn list_workspaces(
    State(state): State<AppState>,
) -> Result<Json<Vec<Workspace>>, VeronError> {
    Ok(Json(state.manager.list_workspaces()))
}

pub async fn create_workspace(
    State(state): State<AppState>,
    Json(payload): Json<CreateWorkspacePayload>,
) -> Result<Json<Workspace>, VeronError> {
    let name = payload.name.trim();
    if name.is_empty() {
        return Err(VeronError::bad_request("Workspace name cannot be empty"));
    }

    if let Some(ref raw_path) = payload.path {
        let trimmed = raw_path.trim();
        if !trimmed.is_empty()
            && (crate::fs_policy::is_filesystem_root(trimmed)
                || crate::fs_policy::is_protected_path(trimmed, crate::fs_policy::FsScope::Local))
        {
            return Err(VeronError::new(
                StatusCode::FORBIDDEN,
                "Workspace path cannot be a filesystem root or protected system directory",
            ));
        }
    }

    let ws = state.manager.add_workspace(
        name.to_string(),
        payload.path,
        payload.kind,
        payload.branch,
        None,
    );
    Ok(Json(ws))
}

pub async fn delete_workspace(State(state): State<AppState>, Path(id): Path<String>) -> StatusCode {
    let manager = state.manager.clone();
    match tokio::task::spawn_blocking(move || manager.remove_workspace(&id)).await {
        Ok(true) => StatusCode::OK,
        _ => StatusCode::NOT_FOUND,
    }
}

pub async fn rename_workspace(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<RenameWorkspacePayload>,
) -> Result<StatusCode, VeronError> {
    if state.manager.rename_workspace(&id, &payload.name) {
        Ok(StatusCode::OK)
    } else {
        Err(VeronError::not_found("Workspace not found"))
    }
}
