use crate::server::AppState;
use axum::{
    extract::{Multipart, Path, Query, State},
    http::StatusCode,
    response::Response,
    Json,
};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path as StdPath, PathBuf};
use tokio::io::AsyncWriteExt;
use tokio::task::spawn_blocking;

use super::types::{FileEntry, ListFilesResponse, UploadFileResult};
use crate::fs_policy;
use crate::server::handlers::files_archive::{
    build_zip_archive_to_temp_file, extract_zip_archive_safe, stream_temp_zip_response,
    TempFileGuard, MAX_EXTRACT_ENTRIES, MAX_EXTRACT_UNCOMPRESSED_BYTES,
};

#[derive(Deserialize)]
pub struct MkdirPayload {
    pub dir_name: String,
    pub sub_path: Option<String>,
}

#[derive(Deserialize)]
pub struct DeleteFilePayload {
    pub name: String,
    pub sub_path: Option<String>,
}

/// Helper: Resolves and strictly verifies that target directory is confined within allowed workspace base path
pub fn resolve_safe_dir(base_dir: &str, sub_path: Option<&str>) -> Result<PathBuf, StatusCode> {
    let base = PathBuf::from(base_dir);
    if !base.exists() {
        return Err(StatusCode::NOT_FOUND);
    }
    let canon_base = base.canonicalize().map_err(|_| StatusCode::NOT_FOUND)?;
    if !canon_base.is_dir() {
        return Err(StatusCode::NOT_FOUND);
    }

    match sub_path {
        Some(sub) if !sub.trim().is_empty() => {
            let s = sub.trim();
            // Block Windows drive prefixes (C:), alternate data streams, absolute paths, and UNC prefixes
            if s.contains(':') || s.starts_with('/') || s.starts_with('\\') {
                return Err(StatusCode::FORBIDDEN);
            }

            let p = StdPath::new(s);
            for comp in p.components() {
                match comp {
                    std::path::Component::Normal(c) => {
                        let c_str = c.to_string_lossy();
                        if c_str.contains(':') || c_str.contains("..") {
                            return Err(StatusCode::FORBIDDEN);
                        }
                    }
                    std::path::Component::CurDir => {}
                    _ => return Err(StatusCode::FORBIDDEN),
                }
            }

            let candidate = canon_base.join(p);
            if !candidate.exists() {
                return Err(StatusCode::NOT_FOUND);
            }

            let canon_target = candidate
                .canonicalize()
                .map_err(|_| StatusCode::NOT_FOUND)?;
            // Strict confinement: canonical target MUST strictly start with canonical base
            if !canon_target.starts_with(&canon_base) {
                return Err(StatusCode::FORBIDDEN);
            }
            if !canon_target.is_dir() {
                return Err(StatusCode::BAD_REQUEST);
            }
            Ok(canon_target)
        }
        _ => Ok(canon_base),
    }
}

/// GET /api/workspaces/:id/files - List files in workspace (or subfolder)
pub async fn list_workspace_files(
    Query(params): Query<HashMap<String, String>>,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ListFilesResponse>, StatusCode> {
    let ws = match state.manager.get_workspace(&id) {
        Some(w) => w,
        None => return Err(StatusCode::NOT_FOUND),
    };

    let sub_path = params.get("path").map(|s| s.as_str());
    let target_dir = resolve_safe_dir(&ws.path, sub_path)?;

    let target_clone = target_dir.clone();
    let entries = spawn_blocking(move || {
        let mut list = Vec::new();
        if let Ok(read_dir) = std::fs::read_dir(&target_clone) {
            for entry in read_dir.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with('.') && name != ".veron" {
                    continue; // skip hidden dotfiles by default
                }
                let meta = entry.metadata().ok();
                let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
                let size = match meta.as_ref() {
                    Some(m) if !m.is_dir() => m.len(),
                    _ => 0,
                };
                let modified_ms = meta
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);

                list.push(FileEntry {
                    name,
                    is_dir,
                    size,
                    modified_ms,
                });
            }
        }
        list.sort_by(|a, b| {
            if a.is_dir != b.is_dir {
                b.is_dir.cmp(&a.is_dir)
            } else {
                a.name.to_lowercase().cmp(&b.name.to_lowercase())
            }
        });
        list
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(ListFilesResponse {
        current_path: target_dir.to_string_lossy().to_string(),
        entries,
    }))
}

/// POST /api/workspaces/:id/files/upload - Upload file or archive with optional auto-extract
pub async fn upload_workspace_file(
    Query(params): Query<HashMap<String, String>>,
    State(state): State<AppState>,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<Json<UploadFileResult>, (StatusCode, String)> {
    let ws = match state.manager.get_workspace(&id) {
        Some(w) => w,
        None => return Err((StatusCode::NOT_FOUND, "Workspace not found".into())),
    };

    let sub_path = params.get("path").map(|s| s.as_str());
    let target_dir = resolve_safe_dir(&ws.path, sub_path)
        .map_err(|status| (status, "Invalid destination path".into()))?;

    let auto_extract = params
        .get("auto_extract")
        .map(|v| v == "true" || v == "1")
        .unwrap_or(true);

    let mut saved_filename = String::new();
    let temp_upload_path =
        std::env::temp_dir().join(format!("veron_upload_{}.tmp", uuid::Uuid::new_v4()));
    let mut temp_file = tokio::fs::File::create(&temp_upload_path)
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to create temp upload file: {}", e),
            )
        })?;

    // Own the temp file from the moment it exists: if the client disconnects
    // mid-upload the handler future is dropped and the partially written file
    // would otherwise stay in %TEMP% forever.
    let mut temp_guard = Some(TempFileGuard(temp_upload_path.clone()));

    let mut total_uploaded: u64 = 0;
    const MAX_UPLOAD_SIZE: u64 = 1024 * 1024 * 1024; // 1 GB max upload body

    loop {
        let field_opt = multipart.next_field().await.map_err(|e| {
            (
                StatusCode::BAD_REQUEST,
                format!("Malformed multipart upload: {}", e),
            )
        })?;
        let Some(mut field) = field_opt else {
            break;
        };
        if let Some(name) = field.file_name() {
            saved_filename = name.to_string();
            loop {
                let chunk_opt = field.chunk().await.map_err(|e| {
                    (
                        StatusCode::BAD_REQUEST,
                        format!("Upload stream interrupted: {}", e),
                    )
                })?;
                let Some(chunk) = chunk_opt else {
                    break;
                };
                total_uploaded += chunk.len() as u64;
                if total_uploaded > MAX_UPLOAD_SIZE {
                    drop(temp_file);
                    return Err((
                        StatusCode::PAYLOAD_TOO_LARGE,
                        "Upload exceeds max allowed limit (1 GB)".into(),
                    ));
                }
                if let Err(e) = temp_file.write_all(&chunk).await {
                    drop(temp_file);
                    return Err((
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("Failed to write upload data: {}", e),
                    ));
                }
            }
            break;
        }
    }

    let _ = temp_file.flush().await;
    drop(temp_file);

    if saved_filename.is_empty() || total_uploaded == 0 {
        let _ = tokio::fs::remove_file(&temp_upload_path).await;
        return Err((
            StatusCode::BAD_REQUEST,
            "No file provided in multipart".into(),
        ));
    }

    // Clean filename
    let clean_name = StdPath::new(&saved_filename)
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_else(|| "upload.bin".to_string());

    let is_zip = clean_name.to_lowercase().ends_with(".zip");
    let target_dir_clone = target_dir.clone();
    let clean_name_clone = clean_name.clone();
    let temp_upload_path_clone = temp_upload_path.clone();

    let moved_guard = temp_guard.take();
    let result = spawn_blocking(move || -> Result<(bool, usize, String), String> {
        let _cleanup = moved_guard;

        if is_zip && auto_extract {
            let (extracted_count, msg) = extract_zip_archive_safe(
                &temp_upload_path_clone,
                &target_dir_clone,
                MAX_EXTRACT_ENTRIES,
                MAX_EXTRACT_UNCOMPRESSED_BYTES,
            )?;
            Ok((true, extracted_count, msg))
        } else {
            // Save single file directly
            let dest_path = target_dir_clone.join(&clean_name_clone);
            if !dest_path.starts_with(&target_dir_clone) {
                return Err("Invalid destination file path".into());
            }

            if std::fs::rename(&temp_upload_path_clone, &dest_path).is_err() {
                // Fallback if cross-device move
                let mut infile = File::open(&temp_upload_path_clone).map_err(|e| e.to_string())?;
                let mut outfile = File::create(&dest_path).map_err(|e| e.to_string())?;
                std::io::copy(&mut infile, &mut outfile).map_err(|e| e.to_string())?;
            }

            Ok((
                false,
                1,
                format!(
                    "Saved {} to {}",
                    clean_name_clone,
                    target_dir_clone.display()
                ),
            ))
        }
    })
    .await
    .map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Thread join error".into(),
        )
    })?;

    match result {
        Ok((extracted, file_count, message)) => Ok(Json(UploadFileResult {
            success: true,
            filename: clean_name,
            extracted,
            file_count,
            message,
        })),
        Err(err) => Err((StatusCode::BAD_REQUEST, err)),
    }
}

/// GET /api/workspaces/:id/files/download - Download workspace or folder as ZIP archive
pub async fn download_workspace_archive(
    Query(params): Query<HashMap<String, String>>,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, StatusCode> {
    let ws = match state.manager.get_workspace(&id) {
        Some(w) => w,
        None => return Err(StatusCode::NOT_FOUND),
    };

    let sub_path = params.get("path").map(|s| s.as_str());
    let target_dir = resolve_safe_dir(&ws.path, sub_path)?;

    let ws_name = ws.name.clone();
    let temp_zip_path = spawn_blocking(move || build_zip_archive_to_temp_file(&target_dir))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let archive_name = format!("{}.zip", ws_name.replace(' ', "_"));
    stream_temp_zip_response(temp_zip_path, &archive_name).await
}

/// POST /api/workspaces/:id/files/mkdir - Create a new directory inside workspace
pub async fn create_workspace_folder(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<MkdirPayload>,
) -> Result<StatusCode, (StatusCode, String)> {
    let ws = match state.manager.get_workspace(&id) {
        Some(w) => w,
        None => return Err((StatusCode::NOT_FOUND, "Workspace not found".into())),
    };

    let sub_path = payload.sub_path.as_deref();
    let target_dir = resolve_safe_dir(&ws.path, sub_path)
        .map_err(|status| (status, "Invalid directory path".into()))?;

    let clean_dir_name = payload.dir_name.trim();
    if !fs_policy::is_valid_entry_name(clean_dir_name) {
        return Err((StatusCode::BAD_REQUEST, "Invalid folder name".into()));
    }

    let new_folder_path = target_dir.join(clean_dir_name);
    if !new_folder_path.starts_with(&target_dir) {
        return Err((StatusCode::FORBIDDEN, "Invalid folder path".into()));
    }

    match std::fs::create_dir_all(&new_folder_path) {
        Ok(_) => Ok(StatusCode::CREATED),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to create folder: {}", e),
        )),
    }
}

/// DELETE /api/workspaces/:id/files/delete - Delete file or directory inside workspace
pub async fn delete_workspace_file(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<DeleteFilePayload>,
) -> Result<StatusCode, (StatusCode, String)> {
    let ws = match state.manager.get_workspace(&id) {
        Some(w) => w,
        None => return Err((StatusCode::NOT_FOUND, "Workspace not found".into())),
    };

    let sub_path = payload.sub_path.as_deref();
    let target_dir = resolve_safe_dir(&ws.path, sub_path)
        .map_err(|status| (status, "Invalid directory path".into()))?;

    let clean_name = payload.name.trim();
    if !fs_policy::is_valid_entry_name(clean_name) {
        return Err((StatusCode::BAD_REQUEST, "Invalid item name".into()));
    }

    let item_path = target_dir.join(clean_name);
    let symlink_meta = match std::fs::symlink_metadata(&item_path) {
        Ok(m) => m,
        Err(_) => return Err((StatusCode::NOT_FOUND, "Item not found".into())),
    };

    // If not a symlink, verify canonical confinement
    if !symlink_meta.is_symlink() {
        let canon_item = item_path
            .canonicalize()
            .map_err(|_| (StatusCode::NOT_FOUND, "Item not found".into()))?;
        if !canon_item.starts_with(&target_dir) {
            return Err((StatusCode::FORBIDDEN, "Access denied".into()));
        }
    }

    let res = spawn_blocking(move || {
        if symlink_meta.is_dir() && !symlink_meta.is_symlink() {
            std::fs::remove_dir_all(&item_path)
        } else {
            std::fs::remove_file(&item_path)
        }
    })
    .await
    .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Task failed".into()))?;

    match res {
        Ok(_) => Ok(StatusCode::OK),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to delete: {}", e),
        )),
    }
}
