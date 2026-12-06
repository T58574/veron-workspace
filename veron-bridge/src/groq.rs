use reqwest::multipart::{Form, Part};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;

pub const DEFAULT_GROQ_BASE_URL: &str = "https://api.groq.com/openai/v1";
pub const DEFAULT_WHISPER_MODEL: &str = "whisper-large-v3-turbo";
pub const DEFAULT_CHAT_MODEL: &str = "llama-3.3-70b-versatile";
/// Groq Whisper API enforces a 25 MB upload limit.
pub const MAX_WHISPER_FILE_BYTES: u64 = 25 * 1024 * 1024;
const MAX_WHISPER_PROMPT_CHARS: usize = 800;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".to_string(),
            content: content.into(),
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".to_string(),
            content: content.into(),
        }
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: "assistant".to_string(),
            content: content.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroqChatReply {
    pub content: String,
    pub model: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
}

#[derive(Clone)]
pub struct GroqClient {
    api_key: String,
    base_url: String,
    chat_model: String,
    whisper_model: String,
    whisper_language: Option<String>,
    whisper_prompt: Option<String>,
    http: Client,
}

#[derive(Debug, Deserialize)]
struct WhisperResponse {
    text: String,
}

#[derive(Debug, Serialize)]
struct ChatCompletionRequest<'a> {
    model: &'a str,
    messages: &'a [ChatMessage],
    temperature: f32,
    max_tokens: u32,
}

#[derive(Debug, Deserialize)]
struct ChatCompletionResponse {
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    choices: Vec<ChatChoice>,
    #[serde(default)]
    usage: Option<ChatUsage>,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: ChatChoiceMessage,
}

#[derive(Debug, Deserialize)]
struct ChatChoiceMessage {
    #[serde(default)]
    content: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ChatUsage {
    #[serde(default)]
    prompt_tokens: u64,
    #[serde(default)]
    completion_tokens: u64,
    #[serde(default)]
    total_tokens: u64,
}

#[derive(Debug, Deserialize)]
struct GroqErrorEnvelope {
    error: Option<GroqErrorDetail>,
}

#[derive(Debug, Deserialize)]
struct GroqErrorDetail {
    message: Option<String>,
}

impl GroqClient {
    pub fn new(
        api_key: impl Into<String>,
        whisper_model: impl Into<String>,
        whisper_language: Option<String>,
        whisper_prompt: Option<String>,
    ) -> Result<Self, String> {
        let http = Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| format!("Failed to build Groq HTTP client: {}", e))?;

        let whisper_model = {
            let m = whisper_model.into();
            let t = m.trim();
            if t.is_empty() {
                DEFAULT_WHISPER_MODEL.to_string()
            } else {
                t.to_string()
            }
        };

        Ok(Self {
            api_key: api_key.into().trim().to_string(),
            base_url: DEFAULT_GROQ_BASE_URL.to_string(),
            chat_model: DEFAULT_CHAT_MODEL.to_string(),
            whisper_model,
            whisper_language: whisper_language
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            whisper_prompt: whisper_prompt
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            http,
        })
    }

    pub fn with_chat_model(mut self, model: impl Into<String>) -> Self {
        let m = model.into();
        let t = m.trim();
        if !t.is_empty() {
            self.chat_model = t.to_string();
        }
        self
    }

    pub fn chat_model(&self) -> &str {
        &self.chat_model
    }

    #[cfg(test)]
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }

    pub fn is_configured(&self) -> bool {
        !self.api_key.is_empty()
    }

    pub async fn chat_completion(
        &self,
        messages: &[ChatMessage],
        model_override: Option<&str>,
    ) -> Result<GroqChatReply, String> {
        if !self.is_configured() {
            return Err("GROQ_API_KEY is not configured".to_string());
        }
        if messages.is_empty() {
            return Err("Chat messages list is empty".to_string());
        }

        let model = model_override
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .unwrap_or(&self.chat_model);

        let payload = ChatCompletionRequest {
            model,
            messages,
            temperature: 0.7,
            max_tokens: 2048,
        };

        let url = format!("{}/chat/completions", self.base_url);
        let resp = self
            .http
            .post(&url)
            .bearer_auth(&self.api_key)
            .header(
                reqwest::header::USER_AGENT,
                concat!("veron-bridge/", env!("CARGO_PKG_VERSION")),
            )
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("Groq chat request failed: {}", e))?;

        let status = resp.status();
        let body = resp
            .text()
            .await
            .map_err(|e| format!("Failed to read Groq chat response: {}", e))?;

        if !status.is_success() {
            return Err(format!(
                "Groq chat HTTP {}: {}",
                status.as_u16(),
                extract_groq_error(&body)
            ));
        }

        parse_chat_completion_response(&body, model)
    }

    pub async fn transcribe_audio(
        &self,
        audio_bytes: Vec<u8>,
        filename: &str,
        mime_type: Option<&str>,
    ) -> Result<String, String> {
        if !self.is_configured() {
            return Err("GROQ_API_KEY is not configured".to_string());
        }
        if audio_bytes.is_empty() {
            return Err("Audio file is empty".to_string());
        }
        if audio_bytes.len() as u64 > MAX_WHISPER_FILE_BYTES {
            return Err(format!(
                "Audio file too large for Groq Whisper ({} bytes, limit {} bytes)",
                audio_bytes.len(),
                MAX_WHISPER_FILE_BYTES
            ));
        }

        let (upload_name, upload_mime) = normalize_audio_upload(filename, mime_type);
        let file_part = Part::bytes(audio_bytes)
            .file_name(upload_name)
            .mime_str(&upload_mime)
            .map_err(|e| format!("Invalid audio MIME type: {}", e))?;

        let mut form = Form::new()
            .text("model", self.whisper_model.clone())
            .part("file", file_part);

        if let Some(ref lang) = self.whisper_language {
            form = form.text("language", lang.clone());
        }
        if let Some(ref prompt) = self.whisper_prompt {
            let truncated: String = prompt.chars().take(MAX_WHISPER_PROMPT_CHARS).collect();
            form = form.text("prompt", truncated);
        }

        let url = format!("{}/audio/transcriptions", self.base_url);
        let resp = self
            .http
            .post(&url)
            .bearer_auth(&self.api_key)
            .header(
                reqwest::header::USER_AGENT,
                concat!("veron-bridge/", env!("CARGO_PKG_VERSION")),
            )
            .multipart(form)
            .send()
            .await
            .map_err(|e| format!("Groq Whisper request failed: {}", e))?;

        let status = resp.status();
        let body = resp
            .text()
            .await
            .map_err(|e| format!("Failed to read Groq Whisper response: {}", e))?;

        if !status.is_success() {
            return Err(format!(
                "Groq Whisper HTTP {}: {}",
                status.as_u16(),
                extract_groq_error(&body)
            ));
        }

        parse_transcription_response(&body)
    }
}

/// Normalizes audio filename and MIME type for Groq Whisper.
///
/// Telegram delivers voice notes with a `.oga` extension, which Groq Whisper rejects (HTTP 400).
/// Any `.oga` or unsupported extension is rewritten to `.ogg` with `audio/ogg`.
pub fn normalize_audio_upload(filename: &str, mime_type: Option<&str>) -> (String, String) {
    let base = filename.rsplit(['/', '\\']).next().unwrap_or("").trim();

    let path = Path::new(base);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "." && *s != "..")
        .unwrap_or("voice");
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.trim().to_ascii_lowercase())
        .unwrap_or_default();

    let mapped_mime = match ext.as_str() {
        "flac" => Some("audio/flac"),
        "mp3" | "mpga" | "mpeg" => Some("audio/mpeg"),
        "mp4" | "m4a" => Some("audio/mp4"),
        "ogg" => Some("audio/ogg"),
        "opus" => Some("audio/opus"),
        "wav" => Some("audio/wav"),
        "webm" => Some("audio/webm"),
        _ => None,
    };

    match mapped_mime {
        Some(default_mime) => {
            let chosen_mime = mime_type
                .map(str::trim)
                .filter(|m| m.starts_with("audio/") || m.starts_with("video/"))
                .unwrap_or(default_mime);
            (format!("{}.{}", stem, ext), chosen_mime.to_string())
        }
        None => (format!("{}.ogg", stem), "audio/ogg".to_string()),
    }
}

fn parse_transcription_response(body: &str) -> Result<String, String> {
    let parsed: WhisperResponse =
        serde_json::from_str(body).map_err(|e| format!("Groq Whisper JSON parse error: {}", e))?;
    Ok(parsed.text.trim().to_string())
}

fn parse_chat_completion_response(
    body: &str,
    fallback_model: &str,
) -> Result<GroqChatReply, String> {
    let parsed: ChatCompletionResponse =
        serde_json::from_str(body).map_err(|e| format!("Groq chat JSON parse error: {}", e))?;
    let content = parsed
        .choices
        .into_iter()
        .next()
        .and_then(|c| c.message.content)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Groq chat returned empty response".to_string())?;
    let model = parsed
        .model
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| fallback_model.to_string());
    let (prompt_tokens, completion_tokens, total_tokens) = match parsed.usage {
        Some(u) => {
            let total = if u.total_tokens > 0 {
                u.total_tokens
            } else {
                u.prompt_tokens.saturating_add(u.completion_tokens)
            };
            (u.prompt_tokens, u.completion_tokens, total)
        }
        None => (0, 0, 0),
    };
    Ok(GroqChatReply {
        content,
        model,
        prompt_tokens,
        completion_tokens,
        total_tokens,
    })
}

fn extract_groq_error(body: &str) -> String {
    if let Ok(env) = serde_json::from_str::<GroqErrorEnvelope>(body) {
        if let Some(msg) = env.error.and_then(|e| e.message) {
            let trimmed = msg.trim();
            if !trimmed.is_empty() {
                return trimmed.chars().take(300).collect();
            }
        }
    }
    let trimmed = body.trim();
    if trimmed.is_empty() {
        "empty error response".to_string()
    } else {
        trimmed.chars().take(300).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn normalize_audio_upload_converts_oga_to_ogg() {
        let (name, mime) = normalize_audio_upload("voice/file_42.oga", Some("audio/ogg"));
        assert_eq!(name, "file_42.ogg");
        assert_eq!(mime, "audio/ogg");

        let (name2, mime2) = normalize_audio_upload("note.OGA", None);
        assert_eq!(name2, "note.ogg");
        assert_eq!(mime2, "audio/ogg");
    }

    #[test]
    fn normalize_audio_upload_preserves_supported_extensions() {
        assert_eq!(
            normalize_audio_upload("track.mp3", None),
            ("track.mp3".to_string(), "audio/mpeg".to_string())
        );
        assert_eq!(
            normalize_audio_upload("memo.m4a", Some("audio/x-m4a")),
            ("memo.m4a".to_string(), "audio/x-m4a".to_string())
        );
        assert_eq!(
            normalize_audio_upload("clip.wav", Some("application/octet-stream")),
            ("clip.wav".to_string(), "audio/wav".to_string())
        );
        assert_eq!(
            normalize_audio_upload("meeting.opus", None),
            ("meeting.opus".to_string(), "audio/opus".to_string())
        );
    }

    #[test]
    fn normalize_audio_upload_handles_unknown_or_empty_names() {
        assert_eq!(
            normalize_audio_upload("", None),
            ("voice.ogg".to_string(), "audio/ogg".to_string())
        );
        assert_eq!(
            normalize_audio_upload("recording.bin", None),
            ("recording.ogg".to_string(), "audio/ogg".to_string())
        );
        assert_eq!(
            normalize_audio_upload("..", None),
            ("voice.ogg".to_string(), "audio/ogg".to_string())
        );
    }

    #[test]
    fn parse_transcription_and_error_responses() {
        assert_eq!(
            parse_transcription_response(r#"{"text":"  Привет, мир! \n"}"#).unwrap(),
            "Привет, мир!"
        );
        assert!(parse_transcription_response(r#"{"oops":true}"#).is_err());

        assert_eq!(
            extract_groq_error(r#"{"error":{"message":"Invalid API Key"}}"#),
            "Invalid API Key"
        );
        assert_eq!(
            extract_groq_error("plain gateway error"),
            "plain gateway error"
        );
        assert_eq!(extract_groq_error("   "), "empty error response");
    }

    #[tokio::test]
    async fn transcribe_audio_validates_preconditions() {
        let unconfigured = GroqClient::new("", DEFAULT_WHISPER_MODEL, None, None).unwrap();
        assert!(!unconfigured.is_configured());
        let err = unconfigured
            .transcribe_audio(b"ogg-bytes".to_vec(), "voice.oga", None)
            .await
            .unwrap_err();
        assert!(err.contains("GROQ_API_KEY"));

        let configured = GroqClient::new("test-key", DEFAULT_WHISPER_MODEL, None, None).unwrap();
        assert!(configured.is_configured());
        let empty_err = configured
            .transcribe_audio(Vec::new(), "voice.oga", None)
            .await
            .unwrap_err();
        assert!(empty_err.contains("empty"));
    }

    #[tokio::test]
    async fn transcribe_audio_sends_multipart_and_parses_response() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let n = socket.read(&mut buf).await.unwrap();
            let req_text = String::from_utf8_lossy(&buf[..n]).to_string();

            let resp_body = r#"{"text":"  check the build logs  "}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                resp_body.len(),
                resp_body
            );
            socket.write_all(resp.as_bytes()).await.unwrap();
            req_text
        });

        let client = GroqClient::new(
            "gsk_test_token",
            "whisper-large-v3-turbo",
            Some("ru".to_string()),
            Some("Veron, Rust".to_string()),
        )
        .unwrap()
        .with_base_url(format!("http://{}", addr));

        let transcript = client
            .transcribe_audio(
                b"fake-ogg-payload".to_vec(),
                "voice/file_7.oga",
                Some("audio/ogg"),
            )
            .await
            .unwrap();
        assert_eq!(transcript, "check the build logs");

        let raw_req = server.await.unwrap();
        assert!(raw_req.starts_with("POST /audio/transcriptions HTTP/1.1"));
        assert!(raw_req.contains("authorization: Bearer gsk_test_token"));
        assert!(raw_req.contains("filename=\"file_7.ogg\""));
        assert!(raw_req.contains("whisper-large-v3-turbo"));
        assert!(raw_req.contains("Veron, Rust"));
    }

    #[tokio::test]
    async fn transcribe_audio_surfaces_http_error_message() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 4096];
            let _ = socket.read(&mut buf).await;
            let resp_body = r#"{"error":{"message":"file format not supported"}}"#;
            let resp = format!(
                "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                resp_body.len(),
                resp_body
            );
            let _ = socket.write_all(resp.as_bytes()).await;
        });

        let client = GroqClient::new("gsk_test_token", DEFAULT_WHISPER_MODEL, None, None)
            .unwrap()
            .with_base_url(format!("http://{}", addr));

        let err = client
            .transcribe_audio(b"bad-audio".to_vec(), "voice.oga", None)
            .await
            .unwrap_err();
        assert!(err.contains("HTTP 400"));
        assert!(err.contains("file format not supported"));
    }

    #[tokio::test]
    async fn chat_completion_sends_request_and_parses_usage() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let n = socket.read(&mut buf).await.unwrap();
            let req_text = String::from_utf8_lossy(&buf[..n]).to_string();

            let resp_body = r#"{"model":"llama-3.3-70b-versatile","choices":[{"message":{"role":"assistant","content":"  Fast answer!  "}}],"usage":{"prompt_tokens":24,"completion_tokens":12,"total_tokens":36}}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                resp_body.len(),
                resp_body
            );
            socket.write_all(resp.as_bytes()).await.unwrap();
            req_text
        });

        let client = GroqClient::new("gsk_chat_test", DEFAULT_WHISPER_MODEL, None, None)
            .unwrap()
            .with_chat_model("llama-3.3-70b-versatile")
            .with_base_url(format!("http://{}", addr));

        let reply = client
            .chat_completion(
                &[
                    ChatMessage::system("Be brief."),
                    ChatMessage::user("Hi there"),
                ],
                None,
            )
            .await
            .unwrap();
        assert_eq!(reply.content, "Fast answer!");
        assert_eq!(reply.model, "llama-3.3-70b-versatile");
        assert_eq!(reply.prompt_tokens, 24);
        assert_eq!(reply.completion_tokens, 12);
        assert_eq!(reply.total_tokens, 36);

        let raw_req = server.await.unwrap();
        assert!(raw_req.starts_with("POST /chat/completions HTTP/1.1"));
        assert!(raw_req.contains("authorization: Bearer gsk_chat_test"));
        assert!(raw_req.contains("Hi there"));
    }

    #[tokio::test]
    async fn chat_completion_validates_and_surfaces_errors() {
        let unconfigured = GroqClient::new("", DEFAULT_WHISPER_MODEL, None, None).unwrap();
        let err = unconfigured
            .chat_completion(&[ChatMessage::user("ping")], None)
            .await
            .unwrap_err();
        assert!(err.contains("GROQ_API_KEY"));

        let configured = GroqClient::new("gsk_key", DEFAULT_WHISPER_MODEL, None, None).unwrap();
        let empty_err = configured.chat_completion(&[], None).await.unwrap_err();
        assert!(empty_err.contains("empty"));
    }
}
