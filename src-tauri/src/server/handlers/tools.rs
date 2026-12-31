use crate::server::AppState;
use axum::{
    extract::{Query, State},
    http::{header, StatusCode},
    response::IntoResponse,
    Json,
};
use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::process::Stdio;
use std::time::{Duration, Instant};

const DEFAULT_EXEC_TIMEOUT_MS: u64 = 15_000;
const MIN_EXEC_TIMEOUT_MS: u64 = 500;
const MAX_EXEC_TIMEOUT_MS: u64 = 120_000;
const MAX_EXEC_OUTPUT_BYTES: usize = 256 * 1024;

#[derive(Deserialize)]
pub struct ExecPayload {
    pub command: String,
    pub shell: Option<String>,
    pub cwd: Option<String>,
    pub timeout_ms: Option<u64>,
}

#[derive(Serialize)]
pub struct ExecResponse {
    pub ok: bool,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub duration_ms: u64,
}

#[derive(Deserialize)]
pub struct OpenUrlPayload {
    pub url: String,
}

#[derive(Deserialize)]
pub struct SetClipboardPayload {
    pub text: String,
}

#[derive(Serialize)]
pub struct ClipboardResponse {
    pub success: bool,
    pub text: Option<String>,
}

pub async fn get_listening_ports_handler(
    Query(params): Query<HashMap<String, String>>,
    State(state): State<AppState>,
) -> Result<Json<Vec<crate::ports::DetectedPort>>, StatusCode> {
    let pids = if let Some(ws_id) = params.get("workspace_id") {
        state.manager.get_workspace_session_pids(ws_id)
    } else {
        vec![]
    };

    let ports = tokio::task::spawn_blocking(move || crate::ports::scan_listening_ports(&pids))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(ports))
}

pub async fn open_url_handler(
    Json(payload): Json<OpenUrlPayload>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    match crate::ports::open_browser_url(&payload.url) {
        Ok(_) => Ok(Json(serde_json::json!({ "ok": true, "url": payload.url }))),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e)),
    }
}

pub async fn set_clipboard_handler(Json(payload): Json<SetClipboardPayload>) -> impl IntoResponse {
    let text_for_task = payload.text.clone();
    match tokio::task::spawn_blocking(move || crate::clipboard::set_clipboard(&text_for_task)).await
    {
        Ok(Ok(_)) => (
            StatusCode::OK,
            Json(ClipboardResponse {
                success: true,
                text: Some(payload.text),
            }),
        )
            .into_response(),
        Ok(Err(err)) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ClipboardResponse {
                success: false,
                text: Some(err),
            }),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ClipboardResponse {
                success: false,
                text: Some(format!("Clipboard task failed: {}", err)),
            }),
        )
            .into_response(),
    }
}

pub async fn get_clipboard_handler() -> impl IntoResponse {
    match tokio::task::spawn_blocking(crate::clipboard::get_clipboard).await {
        Ok(Ok(text)) => (
            StatusCode::OK,
            Json(ClipboardResponse {
                success: true,
                text: Some(text),
            }),
        )
            .into_response(),
        Ok(Err(err)) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ClipboardResponse {
                success: false,
                text: Some(err),
            }),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ClipboardResponse {
                success: false,
                text: Some(format!("Clipboard task failed: {}", err)),
            }),
        )
            .into_response(),
    }
}

pub async fn get_clipboard_image_handler() -> impl IntoResponse {
    match tokio::task::spawn_blocking(crate::clipboard::get_clipboard_image).await {
        Ok(Ok(Some((bytes, mime)))) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, mime),
                (header::CACHE_CONTROL, "no-store"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            bytes,
        )
            .into_response(),
        Ok(Ok(None)) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(err)) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "success": false, "error": err })),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "success": false, "error": format!("Clipboard task failed: {}", err) })),
        )
            .into_response(),
    }
}

fn truncate_utf8_bytes(bytes: &[u8]) -> String {
    if bytes.len() <= MAX_EXEC_OUTPUT_BYTES {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let mut s = String::from_utf8_lossy(&bytes[..MAX_EXEC_OUTPUT_BYTES]).into_owned();
    s.push_str("\n...[output truncated]");
    s
}

/// POST /api/exec — Run a one-shot command on the host machine and return stdout/stderr/exit_code.
pub async fn exec_command_handler(Json(payload): Json<ExecPayload>) -> impl IntoResponse {
    let command = payload.command.trim();
    if command.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ExecResponse {
                ok: false,
                exit_code: None,
                stdout: String::new(),
                stderr: "command must not be empty".to_string(),
                timed_out: false,
                duration_ms: 0,
            }),
        )
            .into_response();
    }

    let timeout_ms = payload
        .timeout_ms
        .unwrap_or(DEFAULT_EXEC_TIMEOUT_MS)
        .clamp(MIN_EXEC_TIMEOUT_MS, MAX_EXEC_TIMEOUT_MS);
    let shell_kind = payload
        .shell
        .as_deref()
        .unwrap_or(if cfg!(target_os = "windows") {
            "powershell"
        } else {
            "bash"
        })
        .trim()
        .to_lowercase();

    let mut cmd = match shell_kind.as_str() {
        "powershell" | "pwsh" => {
            let wrapped = format!(
                "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; {}",
                command
            );
            let utf16_bytes: Vec<u8> = wrapped
                .encode_utf16()
                .flat_map(|unit| unit.to_le_bytes())
                .collect();
            let encoded = BASE64_STANDARD.encode(&utf16_bytes);
            let bin = if shell_kind == "pwsh" {
                "pwsh"
            } else {
                "powershell.exe"
            };
            let mut c = tokio::process::Command::new(bin);
            c.args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-EncodedCommand",
                &encoded,
            ]);
            c
        }
        "cmd" => {
            let mut c = tokio::process::Command::new("cmd.exe");
            c.args(["/C", command]);
            c
        }
        "sh" => {
            let mut c = tokio::process::Command::new("sh");
            c.args(["-c", command]);
            c
        }
        "bash" => {
            let mut c = tokio::process::Command::new("bash");
            c.args(["-lc", command]);
            c
        }
        other => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ExecResponse {
                    ok: false,
                    exit_code: None,
                    stdout: String::new(),
                    stderr: format!(
                        "unsupported shell '{}': expected powershell, pwsh, cmd, bash, or sh",
                        other
                    ),
                    timed_out: false,
                    duration_ms: 0,
                }),
            )
                .into_response();
        }
    };

    if let Some(dir) = payload
        .cwd
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        cmd.current_dir(dir);
    }

    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let started = Instant::now();
    let child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ExecResponse {
                    ok: false,
                    exit_code: None,
                    stdout: String::new(),
                    stderr: format!("failed to spawn shell: {}", err),
                    timed_out: false,
                    duration_ms: started.elapsed().as_millis() as u64,
                }),
            )
                .into_response();
        }
    };
    let child_pid = child.id();

    match tokio::time::timeout(Duration::from_millis(timeout_ms), child.wait_with_output()).await {
        Ok(Ok(output)) => {
            let exit_code = output.status.code();
            let ok = output.status.success();
            (
                StatusCode::OK,
                Json(ExecResponse {
                    ok,
                    exit_code,
                    stdout: truncate_utf8_bytes(&output.stdout),
                    stderr: truncate_utf8_bytes(&output.stderr),
                    timed_out: false,
                    duration_ms: started.elapsed().as_millis() as u64,
                }),
            )
                .into_response()
        }
        Ok(Err(err)) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ExecResponse {
                ok: false,
                exit_code: None,
                stdout: String::new(),
                stderr: format!("command execution error: {}", err),
                timed_out: false,
                duration_ms: started.elapsed().as_millis() as u64,
            }),
        )
            .into_response(),
        Err(_) => {
            if let Some(pid) = child_pid {
                let _ = tokio::task::spawn_blocking(move || kill_process_tree(pid)).await;
            }
            (
                StatusCode::REQUEST_TIMEOUT,
                Json(ExecResponse {
                    ok: false,
                    exit_code: None,
                    stdout: String::new(),
                    stderr: format!("command timed out after {}ms", timeout_ms),
                    timed_out: true,
                    duration_ms: started.elapsed().as_millis() as u64,
                }),
            )
                .into_response()
        }
    }
}

fn kill_process_tree(pid: u32) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(crate::pty::CREATE_NO_WINDOW)
            .status();
    }
    #[cfg(not(target_os = "windows"))]
    {
        if pid > 1 {
            let _ = std::process::Command::new("kill")
                .args(["-TERM", "--", &format!("-{}", pid)])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

#[derive(Deserialize)]
pub struct ReadLinesPayload {
    pub path: String,
    #[serde(default)]
    pub start: Option<usize>,
    #[serde(default)]
    pub end: Option<usize>,
    #[serde(default)]
    pub cwd: Option<String>,
}

/// POST /api/fs/read-lines — Native UTF-8 line-range file reader (avoids PowerShell overhead).
pub async fn read_file_lines_handler(Json(payload): Json<ReadLinesPayload>) -> impl IntoResponse {
    let raw_path = payload.path.trim();
    if raw_path.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "ok": false, "error": "path must not be empty" })),
        )
            .into_response();
    }

    let resolved = {
        let p = std::path::PathBuf::from(raw_path);
        if p.is_absolute() {
            p
        } else if let Some(base) = payload
            .cwd
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            std::path::Path::new(base).join(p)
        } else {
            p
        }
    };

    let start = payload.start.unwrap_or(1).max(1);
    if let Some(end) = payload.end {
        if end < start {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({
                    "ok": false,
                    "error": format!("end ({}) must be >= start ({})", end, start)
                })),
            )
                .into_response();
        }
    }

    let path_for_task = resolved.clone();
    let end_opt = payload.end;
    let res =
        tokio::task::spawn_blocking(move || -> Result<serde_json::Value, (StatusCode, String)> {
            let meta = std::fs::metadata(&path_for_task).map_err(|_| {
                (
                    StatusCode::NOT_FOUND,
                    format!("FILE_NOT_FOUND: {}", path_for_task.display()),
                )
            })?;
            if !meta.is_file() {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!("Not a regular file: {}", path_for_task.display()),
                ));
            }
            const MAX_READ_BYTES: u64 = 16 * 1024 * 1024;
            if meta.len() > MAX_READ_BYTES {
                return Err((
                    StatusCode::PAYLOAD_TOO_LARGE,
                    format!(
                        "File exceeds 16 MiB limit ({} bytes): {}",
                        meta.len(),
                        path_for_task.display()
                    ),
                ));
            }

            let bytes = std::fs::read(&path_for_task).map_err(|e| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("Read error: {}", e),
                )
            })?;
            let text = String::from_utf8_lossy(&bytes);
            let lines: Vec<&str> = text.lines().collect();
            let total_lines = lines.len();
            let actual_end = end_opt.unwrap_or(total_lines).min(total_lines);

            let mut out = String::new();
            let mut truncated = false;
            if start <= actual_end {
                for idx in start..=actual_end {
                    let formatted = format!("{}| {}\n", idx, lines[idx - 1]);
                    if out.len() + formatted.len() > MAX_EXEC_OUTPUT_BYTES {
                        out.push_str("...[output truncated]\n");
                        truncated = true;
                        break;
                    }
                    out.push_str(&formatted);
                }
            }

            Ok(serde_json::json!({
                "ok": true,
                "path": path_for_task.to_string_lossy(),
                "total_lines": total_lines,
                "start": start,
                "end": actual_end,
                "truncated": truncated,
                "content": out,
            }))
        })
        .await;

    match res {
        Ok(Ok(val)) => (StatusCode::OK, Json(val)).into_response(),
        Ok(Err((code, err))) => {
            (code, Json(serde_json::json!({ "ok": false, "error": err }))).into_response()
        }
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "ok": false, "error": format!("Read task failed: {}", err) })),
        )
            .into_response(),
    }
}
