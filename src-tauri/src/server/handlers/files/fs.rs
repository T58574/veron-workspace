use crate::server::AppState;
use axum::{
    extract::{Multipart, Query, State},
    http::StatusCode,
    response::Response,
    Json,
};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs::File;
use std::path::Path as StdPath;
use tokio::io::AsyncWriteExt;
use tokio::task::spawn_blocking;

use super::confinement::{local_fs_allowed_roots, resolve_local_fs_path};
use super::types::{FileEntry, UploadFileResult};
use crate::fs_policy::{self, FsScope};
use crate::server::handlers::files_archive::{
    build_zip_archive_to_temp_file, extract_zip_archive_safe, stream_local_file_response,
    stream_temp_file_response, stream_temp_zip_response, TempFileGuard, MAX_EXTRACT_ENTRIES,
    MAX_EXTRACT_UNCOMPRESSED_BYTES,
};
use crate::server::handlers::files_ssh::{
    get_default_linux_home, run_ssh_delete, run_ssh_download_to_temp_file, run_ssh_list_files,
    run_ssh_mkdir, run_ssh_upload, ServerFsListResponse,
};

/// GET /api/fs/list - List files in remote server or local directory
pub async fn fs_list_handler(
    Query(params): Query<HashMap<String, String>>,
    State(state): State<AppState>,
) -> Result<Json<ServerFsListResponse>, (StatusCode, Json<serde_json::Value>)> {
    let server_id = params.get("server_id").map(|s| s.as_str()).unwrap_or("");
    let path_param = params.get("path").map(|s| s.as_str());

    // 1. If server_id is specified and matches a configured remote server, query via SSH
    if !server_id.is_empty() && server_id != "local" {
        if let Some(srv) = state.manager.get_server(server_id) {
            let target_path = path_param
                .filter(|p| !p.trim().is_empty())
                .map(|p| p.to_string())
                .unwrap_or_else(|| {
                    srv.default_cwd
                        .as_deref()
                        .filter(|c| !c.trim().is_empty())
                        .map(|c| c.to_string())
                        .unwrap_or_else(|| format!("/home/{}", srv.user))
                });

            let res = spawn_blocking(move || run_ssh_list_files(&srv, &target_path))
                .await
                .map_err(|e| {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(serde_json::json!({ "error": format!("Task join error: {}", e) })),
                    )
                })?
                .map_err(|err| {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(serde_json::json!({ "error": err })),
                    )
                })?;

            return Ok(Json(res));
        }
    }

    // 2. Otherwise local fallback:
    let allowed_roots = local_fs_allowed_roots(&state.manager);
    let target_dir = resolve_local_fs_path(path_param, &allowed_roots).map_err(|status| {
        (
            status,
            Json(serde_json::json!({ "error": "Local directory not found" })),
        )
    })?;
    let current_str = target_dir.to_string_lossy().replace('\\', "/");
    let parent_path = target_dir
        .parent()
        .map(|p| p.to_string_lossy().replace('\\', "/"));

    let target_clone = target_dir.clone();
    let entries = spawn_blocking(move || {
        let mut list = Vec::new();
        if let Ok(read_dir) = std::fs::read_dir(&target_clone) {
            for entry in read_dir.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with('.') && name != ".veron" {
                    continue;
                }
                let meta = entry.metadata().ok();
                let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
                // A directory has no size of its own: the block size of the
                // filesystem (4 KB on Linux, 0 on Windows) is not the size of
                // the folder. The remote side reports 0 as well.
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
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("Local read task failed: {}", e) })),
        )
    })?;

    Ok(Json(ServerFsListResponse {
        current_path: current_str,
        parent_path,
        entries,
    }))
}

/// POST /api/fs/upload - Upload and optionally unpack archives on remote server or local path
pub async fn fs_upload_handler(
    Query(params): Query<HashMap<String, String>>,
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Result<Json<UploadFileResult>, (StatusCode, Json<serde_json::Value>)> {
    let server_id = params.get("server_id").map(|s| s.as_str()).unwrap_or("");
    let path_param = params.get("path").map(|s| s.as_str());

    let auto_extract = params
        .get("auto_extract")
        .map(|v| v == "true" || v == "1")
        .unwrap_or(true);

    let mut saved_filename = String::new();
    let temp_upload_path =
        std::env::temp_dir().join(format!("veron_fsupload_{}.tmp", uuid::Uuid::new_v4()));
    let mut temp_file = tokio::fs::File::create(&temp_upload_path)
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": format!("Failed to create temp upload file: {}", e) })),
            )
        })?;

    // Own the temp file from the moment it exists. If the client disconnects
    // mid-upload the handler future is dropped, and without this guard the
    // partially written file would stay in %TEMP% forever.
    let mut temp_guard = Some(TempFileGuard(temp_upload_path.clone()));

    let mut total_uploaded: u64 = 0;
    const MAX_UPLOAD_SIZE: u64 = 1024 * 1024 * 1024; // 1 GB max

    loop {
        let field_opt = multipart.next_field().await.map_err(|e| {
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": format!("Malformed multipart upload: {}", e) })),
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
                        Json(serde_json::json!({ "error": format!("Upload stream interrupted: {}", e) })),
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
                        Json(serde_json::json!({ "error": "Upload exceeds max limit (1 GB)" })),
                    ));
                }
                if let Err(e) = temp_file.write_all(&chunk).await {
                    drop(temp_file);
                    return Err((
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(
                            serde_json::json!({ "error": format!("Failed to write upload data: {}", e) }),
                        ),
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
            Json(serde_json::json!({ "error": "No file provided in multipart upload" })),
        ));
    }

    // 1. If remote server:
    if !server_id.is_empty() && server_id != "local" {
        if let Some(srv) = state.manager.get_server(server_id) {
            let target_dir = path_param
                .filter(|p| !p.trim().is_empty())
                .map(|p| p.to_string())
                .unwrap_or_else(|| {
                    srv.default_cwd
                        .as_deref()
                        .filter(|c| !c.trim().is_empty())
                        .map(|c| c.to_string())
                        .unwrap_or_else(|| format!("/home/{}", srv.user))
                });

            let moved_guard = temp_guard.take();
            let temp_upload_path_clone = temp_upload_path.clone();
            let res = spawn_blocking(move || {
                let _cleanup = moved_guard;
                run_ssh_upload(
                    &srv,
                    &target_dir,
                    &saved_filename,
                    &temp_upload_path_clone,
                    auto_extract,
                )
            })
            .await
            .map_err(|e| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(serde_json::json!({ "error": format!("Task join error: {}", e) })),
                )
            })?
            .map_err(|err| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(serde_json::json!({ "error": err })),
                )
            })?;

            return Ok(Json(res));
        }
    }

    // 2. Otherwise local fallback:
    let allowed_roots = local_fs_allowed_roots(&state.manager);
    let target_dir = resolve_local_fs_path(path_param, &allowed_roots).map_err(|status| {
        let _ = std::fs::remove_file(&temp_upload_path);
        (
            status,
            Json(serde_json::json!({ "error": "Target server directory not found" })),
        )
    })?;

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
            let dest_path = target_dir_clone.join(&clean_name_clone);
            if !dest_path.starts_with(&target_dir_clone) {
                return Err("Invalid destination file path".into());
            }

            if std::fs::rename(&temp_upload_path_clone, &dest_path).is_err() {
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
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("Thread join error: {}", e) })),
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
        Err(err) => Err((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": err })),
        )),
    }
}

/// GET /api/fs/download - Download remote server or local folder as ZIP / file
pub async fn fs_download_handler(
    Query(params): Query<HashMap<String, String>>,
    State(state): State<AppState>,
) -> Result<Response, (StatusCode, Json<serde_json::Value>)> {
    let server_id = params.get("server_id").map(|s| s.as_str()).unwrap_or("");
    let path_param = params.get("path").map(|s| s.as_str()).unwrap_or("");

    // 1. If remote server:
    if !server_id.is_empty() && server_id != "local" {
        if let Some(srv) = state.manager.get_server(server_id) {
            let p = path_param.to_string();
            let (filename, temp_path) =
                spawn_blocking(move || run_ssh_download_to_temp_file(&srv, &p))
                    .await
                    .map_err(|e| {
                        (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(serde_json::json!({ "error": format!("Task join error: {}", e) })),
                        )
                    })?
                    .map_err(|err| {
                        (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(serde_json::json!({ "error": err })),
                        )
                    })?;

            return stream_temp_file_response(temp_path, &filename)
                .await
                .map_err(|status| {
                    (
                        status,
                        Json(serde_json::json!({ "error": "Failed to stream download" })),
                    )
                });
        }
    }

    // 2. Local fallback:
    let allowed_roots = local_fs_allowed_roots(&state.manager);
    let target_path =
        resolve_local_fs_path(Some(path_param), &allowed_roots).map_err(|status| {
            (
                status,
                Json(serde_json::json!({ "error": "Target path not found" })),
            )
        })?;

    if target_path.is_file() {
        let file_name = target_path
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_else(|| "download.bin".to_string());
        return stream_local_file_response(&target_path, &file_name)
            .await
            .map_err(|status| {
                (
                    status,
                    Json(serde_json::json!({ "error": "Failed to stream local file" })),
                )
            });
    }

    let folder_name = target_path
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_else(|| "archive".to_string());

    let target_dir = target_path.clone();
    let temp_zip_path = spawn_blocking(move || build_zip_archive_to_temp_file(&target_dir))
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": format!("Task join error: {}", e) })),
            )
        })?
        .map_err(|err| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": err })),
            )
        })?;

    let archive_name = format!("{}.zip", folder_name.replace(' ', "_"));
    stream_temp_zip_response(temp_zip_path, &archive_name)
        .await
        .map_err(|status| {
            (
                status,
                Json(serde_json::json!({ "error": "Failed to stream archive" })),
            )
        })
}

#[derive(Deserialize)]
pub struct FsMkdirPayload {
    pub path: String,
    pub name: String,
    #[serde(default)]
    pub server_id: Option<String>,
}

/// POST /api/fs/mkdir - Create a new directory in remote server or local path
pub async fn fs_mkdir_handler(
    State(state): State<AppState>,
    Json(payload): Json<FsMkdirPayload>,
) -> Result<StatusCode, (StatusCode, Json<serde_json::Value>)> {
    // 1. If remote server:
    if let Some(sid) = &payload.server_id {
        if !sid.is_empty() && sid != "local" {
            if let Some(srv) = state.manager.get_server(sid) {
                let p = payload.path.clone();
                let n = payload.name.clone();
                spawn_blocking(move || run_ssh_mkdir(&srv, &p, &n))
                    .await
                    .map_err(|e| {
                        (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(serde_json::json!({ "error": format!("Task join error: {}", e) })),
                        )
                    })?
                    .map_err(|err| {
                        (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(serde_json::json!({ "error": err })),
                        )
                    })?;
                return Ok(StatusCode::CREATED);
            }
        }
    }

    // 2. Local fallback:
    let allowed_roots = local_fs_allowed_roots(&state.manager);
    let target_dir =
        resolve_local_fs_path(Some(&payload.path), &allowed_roots).map_err(|status| {
            (
                status,
                Json(serde_json::json!({ "error": "Base path not found" })),
            )
        })?;

    let clean_dir_name = payload.name.trim();
    if !crate::fs_policy::is_valid_entry_name(clean_dir_name) {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "Invalid folder name" })),
        ));
    }

    let new_folder_path = target_dir.join(clean_dir_name);
    match std::fs::create_dir_all(&new_folder_path) {
        Ok(_) => Ok(StatusCode::CREATED),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("Failed to create folder: {}", e) })),
        )),
    }
}

#[derive(Deserialize)]
pub struct FsDeletePayload {
    pub path: String,
    #[serde(default)]
    pub server_id: Option<String>,
}

/// DELETE /api/fs/delete - Delete file or directory in remote server or local path
pub async fn fs_delete_handler(
    State(state): State<AppState>,
    Json(payload): Json<FsDeletePayload>,
) -> Result<StatusCode, (StatusCode, Json<serde_json::Value>)> {
    // 1. If remote server:
    if let Some(sid) = &payload.server_id {
        if !sid.is_empty() && sid != "local" {
            if let Some(srv) = state.manager.get_server(sid) {
                let p = payload.path.clone();
                spawn_blocking(move || run_ssh_delete(&srv, &p))
                    .await
                    .map_err(|e| {
                        (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(serde_json::json!({ "error": format!("Task join error: {}", e) })),
                        )
                    })?
                    .map_err(|err| {
                        (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(serde_json::json!({ "error": err })),
                        )
                    })?;
                return Ok(StatusCode::OK);
            }
        }
    }

    // 2. Local fallback:
    let allowed_roots = local_fs_allowed_roots(&state.manager);
    let target_path =
        resolve_local_fs_path(Some(&payload.path), &allowed_roots).map_err(|status| {
            (
                status,
                Json(serde_json::json!({ "error": "Target path not found" })),
            )
        })?;

    let clean_target = crate::captures::strip_extended_prefix(&target_path);
    let default_home = crate::captures::strip_extended_prefix(
        &get_default_linux_home()
            .canonicalize()
            .unwrap_or_else(|_| get_default_linux_home()),
    );
    let target_str = clean_target.to_string_lossy().replace('\\', "/");
    // The policy owns the list of the protected paths; the home directory of
    // the user is protected here because it depends on the environment.
    let is_protected = clean_target.parent().is_none()
        || clean_target == default_home
        || fs_policy::is_protected_path(&target_str, FsScope::Local);

    if is_protected {
        return Err((
            StatusCode::FORBIDDEN,
            Json(
                serde_json::json!({ "error": "Deleting system or protected directory is forbidden" }),
            ),
        ));
    }

    let res = spawn_blocking(move || {
        if target_path.is_dir() {
            std::fs::remove_dir_all(&target_path)
        } else {
            std::fs::remove_file(&target_path)
        }
    })
    .await
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("Task join error: {}", e) })),
        )
    })?;

    match res {
        Ok(_) => Ok(StatusCode::OK),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("Failed to delete: {}", e) })),
        )),
    }
}
