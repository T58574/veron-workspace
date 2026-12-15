use base64::Engine;
use reqwest::Client;
use serde::Serialize;
use std::net::IpAddr;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, Serialize)]
pub struct VeronStatus {
    pub online: bool,
    pub authorized: bool,
    pub host: String,
    pub port: u16,
    pub sessions_count: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VeronSessionInfo {
    pub id: String,
    pub title: String,
    pub shell: String,
    pub cwd: String,
    pub active_process: String,
    pub is_alive: bool,
    pub status: Option<String>,
    pub server_id: Option<String>,
}

pub fn parse_sessions_json(data: &serde_json::Value) -> Vec<VeronSessionInfo> {
    let arr = match data.as_array() {
        Some(a) => a,
        None => return Vec::new(),
    };
    arr.iter()
        .map(|item| {
            let shell = item["shell"].as_str().unwrap_or("").trim().to_string();
            let title = item["name"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| item["title"].as_str().filter(|s| !s.trim().is_empty()))
                .unwrap_or("terminal")
                .to_string();
            let active_process = item["active_process"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&shell)
                .to_string();
            VeronSessionInfo {
                id: item["id"].as_str().unwrap_or("").to_string(),
                title,
                shell,
                cwd: item["cwd"].as_str().unwrap_or("").to_string(),
                active_process,
                is_alive: item["is_alive"].as_bool().unwrap_or(true),
                status: item["status"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_string),
                server_id: item["server_id"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_string),
            }
        })
        .collect()
}

pub fn parse_clipboard_response(
    status: reqwest::StatusCode,
    data: &serde_json::Value,
) -> Result<String, String> {
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err("Unauthorized (check ~/.veron/token)".to_string());
    }
    let success = data["success"].as_bool();
    if !status.is_success() || success == Some(false) {
        let detail = data["text"]
            .as_str()
            .or_else(|| data["error"].as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("clipboard request failed");
        return Err(format!("HTTP {}: {}", status, detail));
    }
    Ok(data["text"].as_str().unwrap_or_default().to_string())
}

pub fn is_loopback_host(host: &str) -> bool {
    let trimmed = host.trim().trim_start_matches('[').trim_end_matches(']');
    if trimmed.eq_ignore_ascii_case("localhost") {
        return true;
    }
    trimmed
        .parse::<IpAddr>()
        .map(|ip| ip.is_loopback())
        .unwrap_or(false)
}

#[derive(Clone)]
pub struct VeronClient {
    host: String,
    port: u16,
    token: String,
    token_file: PathBuf,
    port_file: PathBuf,
    http: Client,
}

/// Returns true if `target` is an HTTP(S) URL (case-insensitive scheme).
pub fn is_http_url(target: &str) -> bool {
    let lower = target.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// Builds a PowerShell `Start-Process` command that decodes `target` from
/// Base64 UTF-8 at runtime so neither ASCII quotes, Unicode typographic
/// quotes (`‘`/`’`), nor subexpressions can inject PowerShell code.
pub fn build_safe_start_process_ps(target: &str, label: &str) -> Result<String, String> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return Err("Target path cannot be empty".to_string());
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err("Target path contains disallowed control characters".to_string());
    }
    if trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
        return Err("UNC network paths are blocked for pc-open".to_string());
    }
    let b64 = base64::engine::general_purpose::STANDARD.encode(trimmed.as_bytes());
    Ok(format!(
        "$t = [System.Text.Encoding]::UTF8.GetString([System.Convert]::FromBase64String('{}')); Start-Process -FilePath $t; Write-Output '{}'",
        b64, label
    ))
}

impl VeronClient {
    pub fn new(
        host: impl Into<String>,
        port: u16,
        token: impl Into<String>,
        token_file: PathBuf,
    ) -> Result<Self, String> {
        let host = host.into().trim().to_string();
        if !is_loopback_host(&host) {
            return Err(format!(
                "VERON_HOST must be a loopback address (127.0.0.1, ::1, or localhost); refusing '{}'",
                host
            ));
        }
        // Strictly bypass HTTP_PROXY / HTTPS_PROXY / ALL_PROXY for localhost calls
        let http = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| format!("Failed to build HTTP client: {}", e))?;

        let port_file = if token_file.file_name().is_some() {
            token_file.with_file_name("tunnel_port")
        } else {
            PathBuf::new()
        };

        Ok(Self {
            host,
            port,
            token: token.into(),
            token_file,
            port_file,
            http,
        })
    }

    fn resolve_port(&self) -> u16 {
        if !self.port_file.as_os_str().is_empty() {
            if let Ok(raw) = std::fs::read_to_string(&self.port_file) {
                if let Ok(p) = raw.trim().parse::<u16>() {
                    if p > 0 {
                        return p;
                    }
                }
            }
        }
        self.port
    }

    fn base_url(&self) -> String {
        let port = self.resolve_port();
        if self.host.contains(':') && !self.host.starts_with('[') {
            format!("http://[{}]:{}", self.host, port)
        } else {
            format!("http://{}:{}", self.host, port)
        }
    }

    fn resolve_token(&self) -> String {
        if !self.token.trim().is_empty() {
            return self.token.trim().to_string();
        }
        std::fs::read_to_string(&self.token_file)
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    }

    fn auth_header(&self) -> Option<String> {
        let tok = self.resolve_token();
        if tok.is_empty() {
            None
        } else {
            Some(format!("Bearer {}", tok))
        }
    }

    pub async fn fetch_dashboard(&self) -> (VeronStatus, Option<Vec<VeronSessionInfo>>) {
        let port = self.resolve_port();
        let url = format!("{}/api/sessions", self.base_url());
        let mut req = self.http.get(&url).timeout(Duration::from_secs(5));
        if let Some(auth) = self.auth_header() {
            req = req.header("Authorization", auth);
        }

        match req.send().await {
            Ok(resp) => {
                let status = resp.status();
                if status == reqwest::StatusCode::UNAUTHORIZED {
                    return (
                        VeronStatus {
                            online: true,
                            authorized: false,
                            host: self.host.clone(),
                            port,
                            sessions_count: 0,
                            error: Some("Unauthorized (check ~/.veron/token)".to_string()),
                        },
                        None,
                    );
                }
                if !status.is_success() {
                    return (
                        VeronStatus {
                            online: false,
                            authorized: false,
                            host: self.host.clone(),
                            port,
                            sessions_count: 0,
                            error: Some(format!("HTTP {}", status)),
                        },
                        None,
                    );
                }
                let sessions = resp
                    .json::<serde_json::Value>()
                    .await
                    .ok()
                    .map(|v| parse_sessions_json(&v))
                    .unwrap_or_default();
                let count = sessions.len();
                (
                    VeronStatus {
                        online: true,
                        authorized: true,
                        host: self.host.clone(),
                        port,
                        sessions_count: count,
                        error: None,
                    },
                    Some(sessions),
                )
            }
            Err(err) => (
                VeronStatus {
                    online: false,
                    authorized: false,
                    host: self.host.clone(),
                    port,
                    sessions_count: 0,
                    error: Some(err.to_string()),
                },
                None,
            ),
        }
    }

    pub async fn get_status(&self) -> VeronStatus {
        self.fetch_dashboard().await.0
    }

    pub async fn exec_powershell(
        &self,
        command: &str,
        timeout_secs: u64,
        cwd: Option<&str>,
    ) -> Result<String, String> {
        let url = format!("{}/api/exec", self.base_url());
        let mut body = serde_json::json!({
            "command": command,
            "shell": "powershell",
            "timeout_ms": timeout_secs.saturating_mul(1000),
        });
        if let Some(dir) = cwd {
            if !dir.trim().is_empty() {
                body["cwd"] = serde_json::Value::String(dir.to_string());
            }
        }

        let mut req = self
            .http
            .post(&url)
            .timeout(Duration::from_secs(timeout_secs.saturating_add(10)))
            .json(&body);
        if let Some(auth) = self.auth_header() {
            req = req.header("Authorization", auth);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| format!("Veron request failed: {}", e))?;
        let status = resp.status();
        let raw_text = resp.text().await.unwrap_or_default();
        let data: serde_json::Value = serde_json::from_str(&raw_text)
            .unwrap_or_else(|_| serde_json::json!({ "error": raw_text }));

        if !status.is_success() {
            let msg = data["error"]
                .as_str()
                .or_else(|| data["stderr"].as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Veron exec failed")
                .to_string();
            return Err(format!("HTTP {}: {}", status, msg));
        }

        let stdout = data["stdout"].as_str().unwrap_or_default();
        let stderr = data["stderr"].as_str().unwrap_or_default();
        let ok = data["ok"].as_bool().unwrap_or(true);
        let exit_code = data["exit_code"].as_i64().unwrap_or(0);
        if !ok || exit_code != 0 {
            let detail = if !stderr.trim().is_empty() {
                stderr.trim()
            } else if !stdout.trim().is_empty() {
                stdout.trim()
            } else {
                "Command failed"
            };
            return Err(format!(
                "PowerShell exited with code {}: {}",
                exit_code, detail
            ));
        }
        if !stderr.trim().is_empty() && stdout.trim().is_empty() {
            Ok(stderr.to_string())
        } else if !stderr.trim().is_empty() {
            Ok(format!("{}\n[stderr]\n{}", stdout, stderr))
        } else {
            Ok(stdout.to_string())
        }
    }

    pub async fn open_url(&self, target_url: &str) -> Result<serde_json::Value, String> {
        let url = format!("{}/api/open-url", self.base_url());
        let mut req = self
            .http
            .post(&url)
            .timeout(Duration::from_secs(10))
            .json(&serde_json::json!({ "url": target_url }));
        if let Some(auth) = self.auth_header() {
            req = req.header("Authorization", auth);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("Veron open-url failed: {}", e))?;
        let status = resp.status();
        let raw_text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            let err_msg = serde_json::from_str::<serde_json::Value>(&raw_text)
                .ok()
                .and_then(|v| v["error"].as_str().map(String::from))
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| {
                    if raw_text.trim().is_empty() {
                        format!("Veron open-url failed (HTTP {})", status)
                    } else {
                        raw_text.trim().to_string()
                    }
                });
            return Err(err_msg);
        }
        if raw_text.trim().is_empty() {
            return Ok(serde_json::json!({ "ok": true, "url": target_url }));
        }
        serde_json::from_str(&raw_text)
            .or_else(|_| Ok(serde_json::json!({ "ok": true, "raw": raw_text.trim() })))
    }

    pub async fn get_clipboard(&self) -> Result<String, String> {
        let url = format!("{}/api/clipboard", self.base_url());
        let mut req = self.http.get(&url).timeout(Duration::from_secs(10));
        if let Some(auth) = self.auth_header() {
            req = req.header("Authorization", auth);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("Veron clipboard request failed: {}", e))?;
        let status = resp.status();
        let data: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| format!("Invalid JSON from Veron clipboard: {}", e))?;
        parse_clipboard_response(status, &data)
    }

    pub async fn set_clipboard(&self, text: &str) -> Result<(), String> {
        let url = format!("{}/api/clipboard", self.base_url());
        let mut req = self
            .http
            .post(&url)
            .timeout(Duration::from_secs(10))
            .json(&serde_json::json!({ "text": text }));
        if let Some(auth) = self.auth_header() {
            req = req.header("Authorization", auth);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("Veron clipboard write failed: {}", e))?;
        let status = resp.status();
        let data: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| format!("Invalid JSON from Veron clipboard: {}", e))?;
        parse_clipboard_response(status, &data).map(|_| ())
    }

    pub async fn capture_screen(&self, quality: u8) -> Result<Vec<u8>, String> {
        let q = quality.clamp(30, 95);
        let ps = format!(
            concat!(
                "$ProgressPreference='SilentlyContinue'; ",
                "Add-Type -AssemblyName System.Windows.Forms; ",
                "Add-Type -AssemblyName System.Drawing; ",
                "$b = [System.Windows.Forms.SystemInformation]::VirtualScreen; ",
                "$bmp = New-Object System.Drawing.Bitmap($b.Width, $b.Height); ",
                "$g = [System.Drawing.Graphics]::FromImage($bmp); ",
                "$g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size); ",
                "$ms = New-Object System.IO.MemoryStream; ",
                "$codec = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object {{ $_.MimeType -eq 'image/jpeg' }}; ",
                "$ep = New-Object System.Drawing.Imaging.EncoderParameters(1); ",
                "$ep.Param[0] = New-Object System.Drawing.Imaging.EncoderParameter([System.Drawing.Imaging.Encoder]::Quality, [long]{}); ",
                "$bmp.Save($ms, $codec, $ep); ",
                "$g.Dispose(); $bmp.Dispose(); ",
                "[Convert]::ToBase64String($ms.ToArray())"
            ),
            q
        );

        let b64 = self.exec_powershell(&ps, 25, None).await?;
        let cleaned: String = b64.chars().filter(|c| !c.is_whitespace()).collect();
        base64::engine::general_purpose::STANDARD
            .decode(cleaned)
            .map_err(|e| format!("Failed to decode screenshot base64: {}", e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_loopback_veron_host() {
        assert!(is_loopback_host("127.0.0.1"));
        assert!(is_loopback_host("::1"));
        assert!(is_loopback_host("[::1]"));
        assert!(is_loopback_host("localhost"));
        assert!(!is_loopback_host("0.0.0.0"));
        assert!(!is_loopback_host("192.168.1.50"));
        assert!(!is_loopback_host("evil.example.com"));

        assert!(VeronClient::new("192.168.1.10", 4567, "", PathBuf::new()).is_err());
        assert!(VeronClient::new("127.0.0.1", 4567, "", PathBuf::new()).is_ok());
    }

    #[test]
    fn resolves_port_from_tunnel_port_file() {
        let dir = std::env::temp_dir().join(format!("veron_port_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let token_file = dir.join("token");
        let port_file = dir.join("tunnel_port");

        let client = VeronClient::new("127.0.0.1", 4567, "", token_file).unwrap();
        assert_eq!(client.resolve_port(), 4567);

        std::fs::write(&port_file, "4568\n").unwrap();
        assert_eq!(client.resolve_port(), 4568);

        std::fs::write(&port_file, "not-a-port").unwrap();
        assert_eq!(client.resolve_port(), 4567);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_sessions_json_with_ssh_and_exited_states() {
        let payload = serde_json::json!([
            {
                "id": "s1",
                "name": "PowerShell 1",
                "shell": "pwsh.exe",
                "cwd": "C:\\dev\\project",
                "is_alive": true,
                "active_process": "cargo.exe",
                "status": "running"
            },
            {
                "id": "s2",
                "title": "Prod VPS",
                "shell": "ssh",
                "cwd": "/srv/app",
                "is_alive": false,
                "server_id": "srv-1"
            }
        ]);

        let list = parse_sessions_json(&payload);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "s1");
        assert_eq!(list[0].title, "PowerShell 1");
        assert_eq!(list[0].active_process, "cargo.exe");
        assert!(list[0].is_alive);
        assert_eq!(list[0].server_id, None);

        assert_eq!(list[1].title, "Prod VPS");
        assert_eq!(list[1].active_process, "ssh");
        assert!(!list[1].is_alive);
        assert_eq!(list[1].server_id.as_deref(), Some("srv-1"));

        assert!(parse_sessions_json(&serde_json::json!({"not": "array"})).is_empty());
    }

    #[test]
    fn parses_clipboard_response_success_and_errors() {
        let ok = parse_clipboard_response(
            reqwest::StatusCode::OK,
            &serde_json::json!({ "success": true, "text": "hello world" }),
        );
        assert_eq!(ok.unwrap(), "hello world");

        let unauth = parse_clipboard_response(
            reqwest::StatusCode::UNAUTHORIZED,
            &serde_json::json!({ "error": "nope" }),
        );
        assert!(unauth.unwrap_err().contains("Unauthorized"));

        let failed = parse_clipboard_response(
            reqwest::StatusCode::INTERNAL_SERVER_ERROR,
            &serde_json::json!({ "success": false, "text": "clipboard busy" }),
        );
        let err = failed.unwrap_err();
        assert!(err.contains("500"));
        assert!(err.contains("clipboard busy"));

        let soft_fail = parse_clipboard_response(
            reqwest::StatusCode::OK,
            &serde_json::json!({ "success": false, "text": "denied" }),
        );
        assert!(soft_fail.unwrap_err().contains("denied"));
    }

    #[tokio::test]
    async fn http_roundtrip_dashboard_and_clipboard() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = tokio::spawn(async move {
            let mut stored_clip = "initial clip".to_string();
            for _ in 0..4 {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 8192];
                let n = sock.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let authed = req
                    .lines()
                    .any(|l| l.eq_ignore_ascii_case("authorization: bearer test-secret"));

                let (status_line, body) = if !authed {
                    (
                        "HTTP/1.1 401 Unauthorized",
                        r#"{"error":"unauthorized"}"#.to_string(),
                    )
                } else if first_line.starts_with("GET /api/sessions ") {
                    (
                        "HTTP/1.1 200 OK",
                        r#"[{"id":"s1","name":"Main","shell":"pwsh","cwd":"C:\\work","is_alive":true,"active_process":"nvim"}]"#
                            .to_string(),
                    )
                } else if first_line.starts_with("GET /api/clipboard ") {
                    (
                        "HTTP/1.1 200 OK",
                        serde_json::json!({ "success": true, "text": stored_clip }).to_string(),
                    )
                } else if first_line.starts_with("POST /api/clipboard ") {
                    if let Some((_, raw_body)) = req.split_once("\r\n\r\n") {
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(raw_body) {
                            if let Some(t) = v["text"].as_str() {
                                stored_clip = t.to_string();
                            }
                        }
                    }
                    (
                        "HTTP/1.1 200 OK",
                        serde_json::json!({ "success": true, "text": stored_clip }).to_string(),
                    )
                } else {
                    (
                        "HTTP/1.1 404 Not Found",
                        r#"{"error":"not found"}"#.to_string(),
                    )
                };

                let resp = format!(
                    "{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    status_line,
                    body.len(),
                    body
                );
                sock.write_all(resp.as_bytes()).await.unwrap();
            }
        });

        let client = VeronClient::new("127.0.0.1", port, "test-secret", PathBuf::new()).unwrap();

        let (st, sessions) = client.fetch_dashboard().await;
        assert!(st.online);
        assert!(st.authorized);
        assert_eq!(st.sessions_count, 1);
        let sessions = sessions.unwrap();
        assert_eq!(sessions[0].title, "Main");
        assert_eq!(sessions[0].active_process, "nvim");

        assert_eq!(client.get_clipboard().await.unwrap(), "initial clip");
        client.set_clipboard("updated <text>").await.unwrap();

        let bad_client = VeronClient::new("127.0.0.1", port, "wrong", PathBuf::new()).unwrap();
        let (bad_st, bad_sessions) = bad_client.fetch_dashboard().await;
        assert!(bad_st.online);
        assert!(!bad_st.authorized);
        assert!(bad_sessions.is_none());

        server.await.unwrap();
    }
}
