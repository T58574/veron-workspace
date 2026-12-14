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

    let ports = crate::ports::scan_listening_ports(&pids);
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
    match crate::clipboard::set_clipboard(&payload.text) {
        Ok(_) => (
            StatusCode::OK,
            Json(ClipboardResponse {
                success: true,
                text: Some(payload.text),
            }),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ClipboardResponse {
                success: false,
                text: Some(err),
            }),
        )
            .into_response(),
    }
}

pub async fn get_clipboard_handler() -> impl IntoResponse {
    match crate::clipboard::get_clipboard() {
        Ok(text) => (
            StatusCode::OK,
            Json(ClipboardResponse {
                success: true,
                text: Some(text),
            }),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ClipboardResponse {
                success: false,
                text: Some(err),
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
        Err(_) => (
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
            .into_response(),
    }
}
