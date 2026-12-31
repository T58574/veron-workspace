use crate::server::AppState;
use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::IntoResponse,
    Json,
};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub struct UploadPayload {
    pub image: String,
    pub filename: Option<String>,
    pub session_id: Option<String>,
    pub paste_to_terminal: Option<bool>,
    pub path_format: Option<String>,
    #[serde(default)]
    pub original_size_bytes: Option<u64>,
}

#[derive(Deserialize)]
pub struct UploadItem {
    pub image: String,
    pub filename: Option<String>,
}

#[derive(Deserialize)]
pub struct BatchUploadPayload {
    pub images: Vec<UploadItem>,
    pub session_id: Option<String>,
    pub path_format: Option<String>,
}

#[derive(Serialize)]
pub struct UploadResponse {
    pub success: bool,
    pub file_path: String,
    pub relative_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_path: Option<String>,
}

#[derive(Serialize)]
pub struct BatchUploadResponse {
    pub success: bool,
    pub count: usize,
    pub files: Vec<crate::session::SavedCapture>,
    pub relative_paths: Vec<String>,
    pub paths_string: String,
}

#[derive(Serialize)]
pub struct CapturesInfo {
    pub count: usize,
    pub size_bytes: u64,
    pub size_formatted: String,
    pub captures_dir: String,
}

#[derive(Deserialize)]
pub struct CleanupCapturesRequest {
    pub older_than_days: Option<u64>,
    #[serde(default)]
    pub older_than_hours: Option<u64>,
    pub max_total_mb: Option<u64>,
}

#[derive(Serialize)]
pub struct CaptureStatsResponse {
    #[serde(flatten)]
    pub stats: crate::session::CaptureStats,
    pub current_count: usize,
    pub current_size_bytes: u64,
    pub captures_dir: String,
    pub capture_ttl_hours: u64,
    pub capture_auto_clean_remote: bool,
}

#[derive(Serialize)]
pub struct CleanupCapturesResponse {
    pub deleted_count: usize,
    pub freed_bytes: u64,
    pub remaining_count: usize,
    pub remaining_size: u64,
}

pub async fn upload_screenshot(
    State(state): State<AppState>,
    Json(payload): Json<UploadPayload>,
) -> Result<Json<UploadResponse>, (StatusCode, String)> {
    let paste_to_terminal = payload.paste_to_terminal.unwrap_or(true);
    let path_format = payload.path_format.as_deref();
    match state.manager.save_image_and_paste_with_stats(
        &payload.image,
        payload.filename.as_deref(),
        payload.session_id.as_deref(),
        paste_to_terminal,
        path_format,
        payload.original_size_bytes,
    ) {
        Ok(capture) => Ok(Json(UploadResponse {
            success: true,
            file_path: capture.file_path,
            relative_path: capture.relative_path,
            remote_path: capture.remote_path,
        })),
        Err(e) => Err((StatusCode::BAD_REQUEST, e)),
    }
}

pub async fn upload_batch_screenshots(
    State(state): State<AppState>,
    Json(payload): Json<BatchUploadPayload>,
) -> Result<Json<BatchUploadResponse>, (StatusCode, String)> {
    let items: Vec<(String, Option<String>)> = payload
        .images
        .into_iter()
        .map(|item| (item.image, item.filename))
        .collect();

    let path_format = payload.path_format.as_deref();
    match state.manager.save_images_batch_and_paste(
        &items,
        payload.session_id.as_deref(),
        path_format,
    ) {
        Ok(captures) => {
            let relative_paths: Vec<String> =
                captures.iter().map(|c| c.relative_path.clone()).collect();
            let paths_string = captures
                .iter()
                .map(|c| {
                    let target = c.remote_path.as_deref().unwrap_or(&c.file_path);
                    crate::session::format_capture_path(target, &c.relative_path, path_format)
                })
                .collect::<Vec<_>>()
                .join(" ");

            Ok(Json(BatchUploadResponse {
                success: true,
                count: captures.len(),
                files: captures,
                relative_paths,
                paths_string,
            }))
        }
        Err(e) => Err((StatusCode::BAD_REQUEST, e)),
    }
}

pub async fn get_captures_info(
    State(state): State<AppState>,
) -> Result<Json<CapturesInfo>, StatusCode> {
    let (count, size_bytes) = state.manager.get_captures_info();
    let captures_dir = state.manager.get_captures_dir_str();
    let size_formatted = if size_bytes < 1024 * 1024 {
        format!("{:.1} KB", size_bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", size_bytes as f64 / (1024.0 * 1024.0))
    };

    Ok(Json(CapturesInfo {
        count,
        size_bytes,
        size_formatted,
        captures_dir,
    }))
}

pub async fn clear_captures(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let deleted = state.manager.clear_captures().unwrap_or(0);
    Ok(Json(serde_json::json!({ "deleted": deleted })))
}

pub async fn cleanup_captures_handler(
    State(state): State<AppState>,
    Json(payload): Json<CleanupCapturesRequest>,
) -> Result<Json<CleanupCapturesResponse>, StatusCode> {
    let hours = payload
        .older_than_hours
        .or_else(|| payload.older_than_days.map(|d| d.saturating_mul(24)));
    let (deleted_count, freed_bytes) = state
        .manager
        .cleanup_captures_by_hours(hours, payload.max_total_mb)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if deleted_count > 0 {
        state
            .manager
            .record_local_cleanup_stats(deleted_count as u64, freed_bytes);
    }
    let (remaining_count, remaining_size) = state.manager.get_captures_info();

    Ok(Json(CleanupCapturesResponse {
        deleted_count,
        freed_bytes,
        remaining_count,
        remaining_size,
    }))
}

pub async fn get_capture_stats_handler(
    State(state): State<AppState>,
) -> Json<CaptureStatsResponse> {
    let stats = state.manager.get_capture_stats();
    let (current_count, current_size_bytes) = state.manager.get_captures_info();
    let captures_dir = state.manager.get_captures_dir_str();
    let settings = state.manager.get_settings();
    Json(CaptureStatsResponse {
        stats,
        current_count,
        current_size_bytes,
        captures_dir,
        capture_ttl_hours: settings.capture_ttl_hours,
        capture_auto_clean_remote: settings.capture_auto_clean_remote,
    })
}

pub async fn prune_remote_captures_handler(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let manager = state.manager.clone();
    let (local_del, local_freed, remote_del, remote_freed) =
        tokio::task::spawn_blocking(move || {
            let (ld, lf) = crate::session::capture_retention::apply_capture_retention(&manager)
                .unwrap_or((0, 0));
            let (rd, rf) =
                crate::session::capture_retention::apply_remote_capture_retention(&manager);
            (ld, lf, rd, rf)
        })
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(serde_json::json!({
        "local_deleted": local_del,
        "local_freed_bytes": local_freed,
        "remote_deleted": remote_del,
        "remote_freed_bytes": remote_freed,
    })))
}

pub async fn open_captures_folder(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    state
        .manager
        .open_captures_in_explorer()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(serde_json::json!({ "opened": true })))
}

pub async fn serve_capture_file_handler(
    Path(filename): Path<String>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    if filename.contains("..") || filename.contains('/') || filename.contains('\\') {
        return (StatusCode::FORBIDDEN, "Invalid filename").into_response();
    }

    let captures_dir = state.manager.get_captures_dir();
    let file_path = captures_dir.join(&filename);

    if !file_path.exists() || !file_path.is_file() {
        return (StatusCode::NOT_FOUND, "Capture not found").into_response();
    }

    match tokio::fs::read(&file_path).await {
        Ok(data) => {
            let ext = std::path::Path::new(&filename)
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default();
            let is_active_content = matches!(
                ext.as_str(),
                "html" | "htm" | "xhtml" | "svg" | "xml" | "js" | "mjs" | "cjs"
            );
            let mime = if is_active_content {
                "application/octet-stream".to_string()
            } else {
                mime_guess::from_path(&filename)
                    .first_or_octet_stream()
                    .to_string()
            };
            let disposition = if is_active_content {
                "attachment"
            } else {
                "inline"
            };
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, mime),
                    (header::CACHE_CONTROL, "public, max-age=86400".to_string()),
                    (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
                    (
                        header::CONTENT_SECURITY_POLICY,
                        "sandbox; default-src 'none'".to_string(),
                    ),
                    (header::CONTENT_DISPOSITION, disposition.to_string()),
                ],
                data,
            )
                .into_response()
        }
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to read capture file",
        )
            .into_response(),
    }
}

pub async fn list_captures_handler(
    State(state): State<AppState>,
) -> Result<Json<Vec<crate::session::CaptureItemDto>>, StatusCode> {
    Ok(Json(state.manager.list_captures()))
}

pub async fn delete_capture_file_handler(
    Path(filename): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    if filename.contains("..") || filename.contains('/') || filename.contains('\\') {
        return Err((StatusCode::FORBIDDEN, "Invalid filename".to_string()));
    }
    match state.manager.delete_capture(&filename) {
        Ok(true) => Ok(Json(
            serde_json::json!({ "success": true, "filename": filename }),
        )),
        Ok(false) => Err((StatusCode::NOT_FOUND, "Capture not found".to_string())),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e)),
    }
}
