use crate::format::format_markdown_to_html;
use crate::rich::{markdown_to_rich_messages, InputRichMessage};
use reqwest::multipart::{Form, Part};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Deserialize)]
pub struct TgUpdate {
    pub update_id: i64,
    pub message: Option<TgMessage>,
    pub callback_query: Option<TgCallbackQuery>,
    #[serde(default)]
    pub stopped_message_generation: Option<TgMessageGenerationStopped>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TgMessageGenerationStopped {
    pub chat: TgChat,
    #[serde(default)]
    pub message_thread_id: Option<i64>,
    pub draft_id: i64,
}

impl TgMessageGenerationStopped {
    pub fn topic_id(&self) -> Option<i64> {
        self.message_thread_id.filter(|&id| id > 0)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct TgForumTopic {
    pub message_thread_id: i64,
    pub name: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub icon_color: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TgMessage {
    pub message_id: i64,
    #[serde(default)]
    pub message_thread_id: Option<i64>,
    #[serde(default)]
    #[allow(dead_code)]
    pub is_topic_message: bool,
    pub from: Option<TgUser>,
    pub chat: TgChat,
    pub text: Option<String>,
    pub caption: Option<String>,
    #[serde(default)]
    pub media_group_id: Option<String>,
    #[serde(default)]
    pub photo: Option<Vec<TgPhotoSize>>,
    #[serde(default)]
    pub document: Option<TgDocument>,
    #[serde(default)]
    pub voice: Option<TgVoice>,
    #[serde(default)]
    pub audio: Option<TgAudio>,
    #[serde(default)]
    pub reply_to_message: Option<Box<TgMessage>>,
}

impl TgMessage {
    /// Returns the positive Telegram forum topic id if the message belongs to a topic.
    pub fn topic_id(&self) -> Option<i64> {
        self.message_thread_id.filter(|&id| id > 0)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct TgPhotoSize {
    pub file_id: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub file_unique_id: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    pub file_size: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TgDocument {
    pub file_id: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub file_unique_id: String,
    pub file_name: Option<String>,
    pub mime_type: Option<String>,
    pub file_size: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TgVoice {
    pub file_id: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub file_unique_id: String,
    #[serde(default)]
    pub duration: u32,
    pub mime_type: Option<String>,
    pub file_size: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TgAudio {
    pub file_id: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub file_unique_id: String,
    #[serde(default)]
    pub duration: u32,
    #[allow(dead_code)]
    pub performer: Option<String>,
    pub title: Option<String>,
    pub file_name: Option<String>,
    pub mime_type: Option<String>,
    pub file_size: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TgFile {
    #[allow(dead_code)]
    pub file_id: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub file_unique_id: String,
    pub file_size: Option<u64>,
    pub file_path: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TgCallbackQuery {
    pub id: String,
    pub from: TgUser,
    pub message: Option<TgMessage>,
    pub data: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TgUser {
    pub id: i64,
    #[serde(default)]
    pub is_bot: bool,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub username: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TgChat {
    pub id: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct InlineButton {
    pub text: String,
    pub callback_data: String,
}

impl InlineButton {
    pub fn new(text: impl Into<String>, callback_data: impl Into<String>) -> Self {
        let mut data = callback_data.into();
        // Telegram enforces a strict 64-byte UTF-8 limit on callback_data.
        while data.len() > 64 {
            data.pop();
        }
        Self {
            text: text.into(),
            callback_data: data,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct InlineKeyboard {
    pub inline_keyboard: Vec<Vec<InlineButton>>,
}

impl InlineKeyboard {
    pub fn new(rows: Vec<Vec<InlineButton>>) -> Self {
        Self {
            inline_keyboard: rows,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.inline_keyboard.is_empty()
    }
}

#[derive(Debug, Deserialize)]
struct TgResponse<T> {
    ok: bool,
    result: Option<T>,
    description: Option<String>,
}

#[derive(Clone)]
pub struct TelegramClient {
    token: String,
    http: Client,
}

impl TelegramClient {
    pub fn new(token: impl Into<String>) -> Result<Self, String> {
        let token = token.into().trim().to_string();
        if token.is_empty() {
            return Err("TELEGRAM_BOT_TOKEN is empty".to_string());
        }
        let http = Client::builder()
            .timeout(Duration::from_secs(45))
            .build()
            .map_err(|e| format!("Failed to build Telegram HTTP client: {}", e))?;
        Ok(Self { token, http })
    }

    fn url(&self, method: &str) -> String {
        format!("https://api.telegram.org/bot{}/{}", self.token, method)
    }

    fn file_url(&self, file_path: &str) -> String {
        format!(
            "https://api.telegram.org/file/bot{}/{}",
            self.token,
            file_path.trim_start_matches('/')
        )
    }

    fn redact_token(&self, raw: &str) -> String {
        redact_secret(raw, &self.token)
    }

    fn fmt_http_err(&self, context: &str, err: reqwest::Error) -> String {
        let stripped = err.without_url().to_string();
        format!("{}: {}", context, self.redact_token(&stripped))
    }

    pub async fn get_file(&self, file_id: &str) -> Result<TgFile, String> {
        let resp = self
            .http
            .post(self.url("getFile"))
            .json(&serde_json::json!({ "file_id": file_id }))
            .send()
            .await
            .map_err(|e| self.fmt_http_err("Telegram getFile failed", e))?;

        let body: TgResponse<TgFile> = resp
            .json()
            .await
            .map_err(|e| self.fmt_http_err("Telegram getFile JSON error", e))?;

        if !body.ok {
            return Err(body
                .description
                .unwrap_or_else(|| "Telegram getFile error".to_string()));
        }
        body.result
            .ok_or_else(|| "Telegram getFile returned empty result".to_string())
    }

    pub async fn download_file(
        &self,
        file_id: &str,
        max_bytes: u64,
    ) -> Result<(Vec<u8>, TgFile), String> {
        let meta = self.get_file(file_id).await?;
        if max_bytes > 0 {
            if let Some(size) = meta.file_size {
                if size > max_bytes {
                    return Err(format!(
                        "Attachment too large ({} bytes, limit {} bytes)",
                        size, max_bytes
                    ));
                }
            }
        }
        let remote_path = meta
            .file_path
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .ok_or_else(|| "Telegram getFile did not return a file_path".to_string())?;

        let resp = self
            .http
            .get(self.file_url(remote_path))
            .timeout(Duration::from_secs(60))
            .send()
            .await
            .map_err(|e| self.fmt_http_err("Telegram file download failed", e))?;

        if !resp.status().is_success() {
            return Err(format!(
                "Telegram file download returned HTTP {}",
                resp.status()
            ));
        }
        if max_bytes > 0 {
            if let Some(len) = resp.content_length() {
                if len > max_bytes {
                    return Err(format!(
                        "Attachment too large ({} bytes, limit {} bytes)",
                        len, max_bytes
                    ));
                }
            }
        }

        let bytes = resp
            .bytes()
            .await
            .map_err(|e| self.fmt_http_err("Telegram file read failed", e))?;
        if max_bytes > 0 && bytes.len() as u64 > max_bytes {
            return Err(format!(
                "Attachment too large ({} bytes, limit {} bytes)",
                bytes.len(),
                max_bytes
            ));
        }

        Ok((bytes.to_vec(), meta))
    }

    pub async fn get_updates(
        &self,
        offset: i64,
        timeout_secs: u64,
    ) -> Result<Vec<TgUpdate>, String> {
        let resp = self
            .http
            .post(self.url("getUpdates"))
            .timeout(Duration::from_secs(timeout_secs + 15))
            .json(&serde_json::json!({
                "offset": offset,
                "timeout": timeout_secs,
                "allowed_updates": ["message", "callback_query", "stopped_message_generation"]
            }))
            .send()
            .await
            .map_err(|e| self.fmt_http_err("Telegram getUpdates failed", e))?;

        let body: TgResponse<Vec<TgUpdate>> = resp
            .json()
            .await
            .map_err(|e| self.fmt_http_err("Telegram getUpdates JSON error", e))?;

        if !body.ok {
            return Err(body
                .description
                .unwrap_or_else(|| "Telegram API error".to_string()));
        }
        Ok(body.result.unwrap_or_default())
    }

    pub async fn set_my_commands(&self, commands: &[(&str, &str)]) {
        self.set_my_commands_for_lang(commands, None).await;
    }

    pub async fn set_my_commands_for_lang(
        &self,
        commands: &[(&str, &str)],
        language_code: Option<&str>,
    ) {
        let list: Vec<serde_json::Value> = commands
            .iter()
            .map(|(cmd, desc)| {
                serde_json::json!({
                    "command": cmd,
                    "description": desc,
                })
            })
            .collect();
        let mut payload = serde_json::json!({ "commands": list });
        if let Some(code) = language_code {
            payload["language_code"] = serde_json::json!(code);
        }
        match self
            .http
            .post(self.url("setMyCommands"))
            .json(&payload)
            .send()
            .await
        {
            Ok(resp) => {
                if !resp.status().is_success() {
                    tracing::warn!("Telegram setMyCommands returned HTTP {}", resp.status());
                }
            }
            Err(err) => {
                tracing::warn!(
                    "{}",
                    self.fmt_http_err("Telegram setMyCommands failed", err)
                );
            }
        }
    }

    /// Configures private-chat forum topics & topic sidebar via Bot API 10.5 `setMySettings`.
    /// Logs a warning on failure instead of aborting daemon startup.
    pub async fn set_my_settings_topics(
        &self,
        has_topics_enabled: bool,
        allows_users_to_create_topics: bool,
        has_topic_sidebar: bool,
    ) {
        let payload = serde_json::json!({
            "has_topics_enabled": has_topics_enabled,
            "allows_users_to_create_topics": allows_users_to_create_topics,
            "has_topic_sidebar": has_topic_sidebar,
        });
        match self
            .http
            .post(self.url("setMySettings"))
            .json(&payload)
            .send()
            .await
        {
            Ok(resp) => {
                match resp.json::<TgResponse<serde_json::Value>>().await {
                    Ok(body) if body.ok => {
                        tracing::info!(
                            "Telegram setMySettings applied (topics={}, user_create={}, sidebar={})",
                            has_topics_enabled,
                            allows_users_to_create_topics,
                            has_topic_sidebar
                        );
                    }
                    Ok(body) => {
                        tracing::warn!(
                            "Telegram setMySettings rejected: {}",
                            body.description.unwrap_or_else(|| "unknown error".into())
                        );
                    }
                    Err(err) => {
                        tracing::warn!(
                            "{}",
                            self.fmt_http_err("Telegram setMySettings JSON error", err)
                        );
                    }
                }
            }
            Err(err) => {
                tracing::warn!(
                    "{}",
                    self.fmt_http_err("Telegram setMySettings failed", err)
                );
            }
        }
    }

    /// Creates a new forum topic in a private chat (with topics enabled) or forum supergroup.
    pub async fn create_forum_topic(&self, chat_id: i64, name: &str) -> Result<TgForumTopic, String> {
        let trimmed: String = name.trim().chars().take(128).collect();
        if trimmed.is_empty() {
            return Err("Topic name cannot be empty".to_string());
        }
        let resp = self
            .http
            .post(self.url("createForumTopic"))
            .json(&serde_json::json!({
                "chat_id": chat_id,
                "name": trimmed,
            }))
            .send()
            .await
            .map_err(|e| self.fmt_http_err("Telegram createForumTopic failed", e))?;

        let body: TgResponse<TgForumTopic> = resp
            .json()
            .await
            .map_err(|e| self.fmt_http_err("Telegram createForumTopic JSON error", e))?;
        if !body.ok {
            return Err(body
                .description
                .unwrap_or_else(|| "Telegram createForumTopic error".to_string()));
        }
        body.result
            .ok_or_else(|| "Telegram createForumTopic returned empty result".to_string())
    }

    /// Streams a partial plain/HTML draft message via Bot API 9.3+ `sendMessageDraft` (private chats only).
    /// Passing `text = ""` renders Telegram's native "Thinking..." placeholder.
    #[allow(clippy::too_many_arguments)]
    pub async fn send_message_draft(
        &self,
        chat_id: i64,
        thread_id: Option<i64>,
        draft_id: i64,
        text: &str,
        html: bool,
        can_stop: bool,
        keep_on_stop: bool,
    ) -> Result<(), String> {
        let mut payload = serde_json::json!({
            "chat_id": chat_id,
            "draft_id": draft_id,
            "text": text,
            "can_stop": can_stop,
            "keep_on_stop": keep_on_stop,
        });
        if let Some(tid) = thread_id.filter(|&id| id > 0) {
            payload["message_thread_id"] = serde_json::json!(tid);
        }
        if html && !text.is_empty() {
            payload["parse_mode"] = serde_json::Value::String("HTML".to_string());
        }
        let resp = self
            .http
            .post(self.url("sendMessageDraft"))
            .json(&payload)
            .send()
            .await
            .map_err(|e| self.fmt_http_err("Telegram sendMessageDraft failed", e))?;

        let body: TgResponse<serde_json::Value> = resp
            .json()
            .await
            .map_err(|e| self.fmt_http_err("Telegram sendMessageDraft JSON error", e))?;
        if !body.ok {
            return Err(body
                .description
                .unwrap_or_else(|| "Telegram sendMessageDraft error".to_string()));
        }
        Ok(())
    }

    /// Streams a partial Rich Message draft via Bot API 10.1+ `sendRichMessageDraft` (private chats only).
    pub async fn send_rich_message_draft(
        &self,
        chat_id: i64,
        thread_id: Option<i64>,
        draft_id: i64,
        rich_message: &InputRichMessage,
        can_stop: bool,
        keep_on_stop: bool,
    ) -> Result<(), String> {
        let mut payload = serde_json::json!({
            "chat_id": chat_id,
            "draft_id": draft_id,
            "rich_message": rich_message,
            "can_stop": can_stop,
            "keep_on_stop": keep_on_stop,
        });
        if let Some(tid) = thread_id.filter(|&id| id > 0) {
            payload["message_thread_id"] = serde_json::json!(tid);
        }
        let resp = self
            .http
            .post(self.url("sendRichMessageDraft"))
            .json(&payload)
            .send()
            .await
            .map_err(|e| self.fmt_http_err("Telegram sendRichMessageDraft failed", e))?;

        let body: TgResponse<serde_json::Value> = resp
            .json()
            .await
            .map_err(|e| self.fmt_http_err("Telegram sendRichMessageDraft JSON error", e))?;
        if !body.ok {
            return Err(body
                .description
                .unwrap_or_else(|| "Telegram sendRichMessageDraft error".to_string()));
        }
        Ok(())
    }

    /// Sends a single structured `InputRichMessage` via Bot API 10.1+ `sendRichMessage`.
    pub async fn send_rich_message_in_thread(
        &self,
        chat_id: i64,
        thread_id: Option<i64>,
        rich_message: &InputRichMessage,
        markup: Option<&InlineKeyboard>,
    ) -> Result<i64, String> {
        let res = self
            .send_rich_raw(chat_id, thread_id, rich_message, markup)
            .await;
        match res {
            Err(err) if thread_id.is_some() && is_thread_not_found_error(&err) => {
                tracing::warn!(
                    "Telegram sendRichMessage thread {:?} rejected, retrying without thread: {}",
                    thread_id,
                    err
                );
                self.send_rich_raw(chat_id, None, rich_message, markup).await
            }
            other => other,
        }
    }

    async fn send_rich_raw(
        &self,
        chat_id: i64,
        thread_id: Option<i64>,
        rich_message: &InputRichMessage,
        markup: Option<&InlineKeyboard>,
    ) -> Result<i64, String> {
        let mut payload = serde_json::json!({
            "chat_id": chat_id,
            "rich_message": rich_message,
        });
        if let Some(tid) = thread_id.filter(|&id| id > 0) {
            payload["message_thread_id"] = serde_json::json!(tid);
        }
        if let Some(kb) = markup {
            if !kb.is_empty() {
                payload["reply_markup"] = serde_json::to_value(kb).unwrap_or_default();
            }
        }
        let resp = self
            .http
            .post(self.url("sendRichMessage"))
            .json(&payload)
            .send()
            .await
            .map_err(|e| self.fmt_http_err("Telegram sendRichMessage failed", e))?;

        let body: TgResponse<serde_json::Value> = resp
            .json()
            .await
            .map_err(|e| self.fmt_http_err("Telegram sendRichMessage JSON error", e))?;
        if !body.ok {
            return Err(body
                .description
                .unwrap_or_else(|| "Telegram sendRichMessage error".to_string()));
        }
        Ok(body
            .result
            .and_then(|v| v["message_id"].as_i64())
            .unwrap_or(0))
    }

    /// Sends Markdown as a native Bot API 10.5 Rich Message (up to 32,768 chars, native tables,
    /// math, lists, collapsible code/quotes), falling back transparently to HTML `sendMessage`
    /// if `sendRichMessage` returns any error.
    pub async fn send_rich_markdown_in_thread(
        &self,
        chat_id: i64,
        thread_id: Option<i64>,
        markdown: &str,
        markup: Option<&InlineKeyboard>,
    ) -> Result<i64, String> {
        let rich_messages = markdown_to_rich_messages(markdown);
        if rich_messages.is_empty() {
            return self
                .send_markdown_in_thread(chat_id, thread_id, markdown, markup)
                .await;
        }
        let total = rich_messages.len();
        let mut last_id = 0i64;
        for (idx, rich_msg) in rich_messages.iter().enumerate() {
            let is_last = idx + 1 == total;
            let kb = if is_last {
                markup.filter(|k| !k.is_empty())
            } else {
                None
            };
            match self
                .send_rich_message_in_thread(chat_id, thread_id, rich_msg, kb)
                .await
            {
                Ok(id) => last_id = id,
                Err(err) => {
                    tracing::warn!(
                        "sendRichMessage failed on part {}/{}, falling back to HTML sendMessage: {}",
                        idx + 1,
                        total,
                        err
                    );
                    if idx == 0 {
                        return self
                            .send_markdown_in_thread(chat_id, thread_id, markdown, markup)
                            .await;
                    }
                    return Err(err);
                }
            }
        }
        Ok(last_id)
    }

    /// Sends an interactive self-contained HTML widget via Bot API 10.4+ `sendWidget` (private chats).
    #[allow(clippy::too_many_arguments)]
    pub async fn send_widget_in_thread(
        &self,
        chat_id: i64,
        thread_id: Option<i64>,
        html: &str,
        width: Option<u32>,
        height: Option<u32>,
        caption: Option<&str>,
        markup: Option<&InlineKeyboard>,
    ) -> Result<i64, String> {
        let mut payload = serde_json::json!({
            "chat_id": chat_id,
            "html": html,
        });
        if let Some(tid) = thread_id.filter(|&id| id > 0) {
            payload["message_thread_id"] = serde_json::json!(tid);
        }
        if let Some(w) = width {
            payload["width"] = serde_json::json!(w);
        }
        if let Some(h) = height {
            payload["height"] = serde_json::json!(h);
        }
        if let Some(cap) = caption.map(str::trim).filter(|s| !s.is_empty()) {
            payload["caption"] = serde_json::Value::String(cap.chars().take(1000).collect());
        }
        if let Some(kb) = markup {
            if !kb.is_empty() {
                payload["reply_markup"] = serde_json::to_value(kb).unwrap_or_default();
            }
        }
        let resp = self
            .http
            .post(self.url("sendWidget"))
            .json(&payload)
            .send()
            .await
            .map_err(|e| self.fmt_http_err("Telegram sendWidget failed", e))?;

        let body: TgResponse<serde_json::Value> = resp
            .json()
            .await
            .map_err(|e| self.fmt_http_err("Telegram sendWidget JSON error", e))?;
        if !body.ok {
            return Err(body
                .description
                .unwrap_or_else(|| "Telegram sendWidget error".to_string()));
        }
        Ok(body
            .result
            .and_then(|v| v["message_id"].as_i64())
            .unwrap_or(0))
    }

    #[allow(dead_code)]
    pub async fn send_chat_action(&self, chat_id: i64, action: &str) {
        self.send_chat_action_in_thread(chat_id, None, action).await;
    }

    pub async fn send_chat_action_in_thread(
        &self,
        chat_id: i64,
        thread_id: Option<i64>,
        action: &str,
    ) {
        let mut payload = serde_json::json!({
            "chat_id": chat_id,
            "action": action,
        });
        if let Some(tid) = thread_id.filter(|&id| id > 0) {
            payload["message_thread_id"] = serde_json::json!(tid);
        }
        let _ = self
            .http
            .post(self.url("sendChatAction"))
            .json(&payload)
            .send()
            .await;
    }

    pub async fn set_message_reaction(&self, chat_id: i64, message_id: i64, emoji: Option<&str>) {
        let reaction = match emoji {
            Some(e) if !e.is_empty() => serde_json::json!([{ "type": "emoji", "emoji": e }]),
            _ => serde_json::json!([]),
        };
        let _ = self
            .http
            .post(self.url("setMessageReaction"))
            .json(&serde_json::json!({
                "chat_id": chat_id,
                "message_id": message_id,
                "reaction": reaction,
            }))
            .send()
            .await;
    }

    pub async fn answer_callback_query(
        &self,
        callback_query_id: &str,
        text: Option<&str>,
        show_alert: bool,
    ) {
        let mut payload = serde_json::json!({
            "callback_query_id": callback_query_id,
            "show_alert": show_alert,
        });
        if let Some(t) = text {
            if !t.is_empty() {
                payload["text"] = serde_json::Value::String(t.chars().take(180).collect());
            }
        }
        let _ = self
            .http
            .post(self.url("answerCallbackQuery"))
            .json(&payload)
            .send()
            .await;
    }

    pub async fn send_message(&self, chat_id: i64, text: &str) -> Result<i64, String> {
        let chunks = split_telegram_chunks(text, 4000);
        let mut last_id = 0i64;
        for chunk in chunks {
            last_id = self.send_single(chat_id, None, &chunk, false, None).await?;
        }
        Ok(last_id)
    }

    pub async fn send_html(
        &self,
        chat_id: i64,
        html: &str,
        markup: Option<&InlineKeyboard>,
    ) -> Result<i64, String> {
        self.send_html_in_thread(chat_id, None, html, markup).await
    }

    pub async fn send_html_in_thread(
        &self,
        chat_id: i64,
        thread_id: Option<i64>,
        html: &str,
        markup: Option<&InlineKeyboard>,
    ) -> Result<i64, String> {
        match self
            .send_single(chat_id, thread_id, html, true, markup)
            .await
        {
            Ok(id) => Ok(id),
            Err(err) if is_html_parse_error(&err) => {
                tracing::warn!("Telegram HTML send failed, falling back to plain: {}", err);
                self.send_single(chat_id, thread_id, html, false, markup)
                    .await
            }
            Err(err) => Err(err),
        }
    }

    /// Splits a Markdown message into Telegram-safe chunks, formats each chunk to HTML,
    /// and attaches `markup` (if non-empty) to the final chunk.
    #[allow(dead_code)]
    pub async fn send_markdown(
        &self,
        chat_id: i64,
        markdown: &str,
        markup: Option<&InlineKeyboard>,
    ) -> Result<i64, String> {
        self.send_markdown_in_thread(chat_id, None, markdown, markup)
            .await
    }

    pub async fn send_markdown_in_thread(
        &self,
        chat_id: i64,
        thread_id: Option<i64>,
        markdown: &str,
        markup: Option<&InlineKeyboard>,
    ) -> Result<i64, String> {
        // Leave headroom for HTML tags expanding character count, and keep code fences balanced.
        let mut chunks = split_markdown_chunks(markdown, 3200);
        // If any single chunk expands beyond Telegram's 4096-char HTML limit (e.g. dense tables),
        // split it into smaller markdown pieces so it still renders as rich HTML.
        let mut refined: Vec<String> = Vec::with_capacity(chunks.len());
        for chunk in chunks.drain(..) {
            if format_markdown_to_html(&chunk).chars().count() > 4090
                && chunk.chars().count() > 800
            {
                let sub = split_markdown_chunks(&chunk, 1800);
                if sub.len() > 1 {
                    refined.extend(sub);
                    continue;
                }
            }
            refined.push(chunk);
        }

        let total = refined.len();
        let mut last_id = 0i64;
        for (idx, chunk) in refined.into_iter().enumerate() {
            let is_last = idx + 1 == total;
            let kb = if is_last {
                markup.filter(|k| !k.is_empty())
            } else {
                None
            };
            let html = format_markdown_to_html(&chunk);
            if html.chars().count() <= 4090 {
                match self.send_single(chat_id, thread_id, &html, true, kb).await {
                    Ok(id) => {
                        last_id = id;
                        continue;
                    }
                    Err(err) if is_html_parse_error(&err) => {
                        tracing::warn!("HTML parse fallback on chunk {}: {}", idx, err);
                    }
                    Err(err) => return Err(err),
                }
            }
            last_id = self
                .send_single(chat_id, thread_id, &chunk, false, kb)
                .await?;
        }
        Ok(last_id)
    }

    async fn send_single(
        &self,
        chat_id: i64,
        thread_id: Option<i64>,
        text: &str,
        html: bool,
        markup: Option<&InlineKeyboard>,
    ) -> Result<i64, String> {
        let res = self
            .send_single_raw(chat_id, thread_id, text, html, markup)
            .await;
        match res {
            Err(err) if thread_id.is_some() && is_thread_not_found_error(&err) => {
                tracing::warn!(
                    "Telegram message_thread_id {:?} rejected, retrying without thread: {}",
                    thread_id,
                    err
                );
                self.send_single_raw(chat_id, None, text, html, markup)
                    .await
            }
            other => other,
        }
    }

    async fn send_single_raw(
        &self,
        chat_id: i64,
        thread_id: Option<i64>,
        text: &str,
        html: bool,
        markup: Option<&InlineKeyboard>,
    ) -> Result<i64, String> {
        let mut payload = serde_json::json!({
            "chat_id": chat_id,
            "text": text,
            "disable_web_page_preview": true,
        });
        if let Some(tid) = thread_id.filter(|&id| id > 0) {
            payload["message_thread_id"] = serde_json::json!(tid);
        }
        if html {
            payload["parse_mode"] = serde_json::Value::String("HTML".to_string());
        }
        if let Some(kb) = markup {
            if !kb.is_empty() {
                payload["reply_markup"] = serde_json::to_value(kb).unwrap_or_default();
            }
        }

        let resp = self
            .http
            .post(self.url("sendMessage"))
            .json(&payload)
            .send()
            .await
            .map_err(|e| self.fmt_http_err("Telegram sendMessage failed", e))?;

        let body: TgResponse<serde_json::Value> = resp
            .json()
            .await
            .map_err(|e| self.fmt_http_err("Telegram sendMessage JSON error", e))?;
        if !body.ok {
            return Err(body
                .description
                .unwrap_or_else(|| "Telegram sendMessage error".to_string()));
        }
        Ok(body
            .result
            .and_then(|v| v["message_id"].as_i64())
            .unwrap_or(0))
    }

    pub async fn edit_message_html(
        &self,
        chat_id: i64,
        message_id: i64,
        html: &str,
        markup: Option<&InlineKeyboard>,
    ) -> Result<(), String> {
        match self
            .edit_single(chat_id, message_id, html, true, markup)
            .await
        {
            Ok(()) => Ok(()),
            Err(err) if is_not_modified_error(&err) => Ok(()),
            Err(err) if is_html_parse_error(&err) => {
                tracing::warn!("Telegram HTML edit failed, falling back to plain: {}", err);
                match self
                    .edit_single(chat_id, message_id, html, false, markup)
                    .await
                {
                    Ok(()) => Ok(()),
                    Err(e) if is_not_modified_error(&e) => Ok(()),
                    Err(e) => Err(e),
                }
            }
            Err(err) => Err(err),
        }
    }

    async fn edit_single(
        &self,
        chat_id: i64,
        message_id: i64,
        text: &str,
        html: bool,
        markup: Option<&InlineKeyboard>,
    ) -> Result<(), String> {
        let mut payload = serde_json::json!({
            "chat_id": chat_id,
            "message_id": message_id,
            "text": text,
            "disable_web_page_preview": true,
        });
        if html {
            payload["parse_mode"] = serde_json::Value::String("HTML".to_string());
        }
        if let Some(kb) = markup {
            payload["reply_markup"] = serde_json::to_value(kb).unwrap_or_default();
        }

        let resp = self
            .http
            .post(self.url("editMessageText"))
            .json(&payload)
            .send()
            .await
            .map_err(|e| self.fmt_http_err("Telegram editMessageText failed", e))?;

        let body: TgResponse<serde_json::Value> = resp
            .json()
            .await
            .map_err(|e| self.fmt_http_err("Telegram editMessageText JSON error", e))?;
        if !body.ok {
            return Err(body
                .description
                .unwrap_or_else(|| "Telegram editMessageText error".to_string()));
        }
        Ok(())
    }

    pub async fn delete_message(&self, chat_id: i64, message_id: i64) {
        let _ = self
            .http
            .post(self.url("deleteMessage"))
            .json(&serde_json::json!({
                "chat_id": chat_id,
                "message_id": message_id,
            }))
            .send()
            .await;
    }

    pub async fn send_photo(
        &self,
        chat_id: i64,
        bytes: Vec<u8>,
        filename: &str,
        caption: &str,
    ) -> Result<i64, String> {
        self.send_photo_in_thread(chat_id, None, bytes, filename, caption)
            .await
    }

    pub async fn send_photo_in_thread(
        &self,
        chat_id: i64,
        thread_id: Option<i64>,
        bytes: Vec<u8>,
        filename: &str,
        caption: &str,
    ) -> Result<i64, String> {
        let part = Part::bytes(bytes).file_name(filename.to_string());
        let mut form = Form::new()
            .text("chat_id", chat_id.to_string())
            .part("photo", part);
        if let Some(tid) = thread_id.filter(|&id| id > 0) {
            form = form.text("message_thread_id", tid.to_string());
        }
        if !caption.trim().is_empty() {
            form = form.text("caption", caption.chars().take(1000).collect::<String>());
        }

        let resp = self
            .http
            .post(self.url("sendPhoto"))
            .multipart(form)
            .send()
            .await
            .map_err(|e| self.fmt_http_err("Telegram sendPhoto failed", e))?;

        let body: TgResponse<serde_json::Value> = resp
            .json()
            .await
            .map_err(|e| self.fmt_http_err("Telegram sendPhoto JSON error", e))?;
        if !body.ok {
            return Err(body
                .description
                .unwrap_or_else(|| "Telegram sendPhoto error".to_string()));
        }
        Ok(body
            .result
            .and_then(|v| v["message_id"].as_i64())
            .unwrap_or(0))
    }

    pub async fn send_document(
        &self,
        chat_id: i64,
        bytes: Vec<u8>,
        filename: &str,
        caption: &str,
    ) -> Result<i64, String> {
        let part = Part::bytes(bytes).file_name(filename.to_string());
        let mut form = Form::new()
            .text("chat_id", chat_id.to_string())
            .part("document", part);
        if !caption.trim().is_empty() {
            form = form.text("caption", caption.chars().take(1000).collect::<String>());
        }

        let resp = self
            .http
            .post(self.url("sendDocument"))
            .multipart(form)
            .send()
            .await
            .map_err(|e| self.fmt_http_err("Telegram sendDocument failed", e))?;

        let body: TgResponse<serde_json::Value> = resp
            .json()
            .await
            .map_err(|e| self.fmt_http_err("Telegram sendDocument JSON error", e))?;
        if !body.ok {
            return Err(body
                .description
                .unwrap_or_else(|| "Telegram sendDocument error".to_string()));
        }
        Ok(body
            .result
            .and_then(|v| v["message_id"].as_i64())
            .unwrap_or(0))
    }
}

fn redact_secret(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        return text.to_string();
    }
    text.replace(secret, "<redacted>")
}

fn is_html_parse_error(err: &str) -> bool {
    let low = err.to_ascii_lowercase();
    low.contains("can't parse entities") || low.contains("parse entities")
}

fn is_not_modified_error(err: &str) -> bool {
    err.to_ascii_lowercase().contains("message is not modified")
}

fn is_thread_not_found_error(err: &str) -> bool {
    err.to_ascii_lowercase()
        .contains("message thread not found")
}

pub fn select_best_photo(photos: &[TgPhotoSize]) -> Option<&TgPhotoSize> {
    photos.iter().max_by_key(|p| {
        (
            u64::from(p.width).saturating_mul(u64::from(p.height)),
            p.file_size.unwrap_or(0),
        )
    })
}

pub fn split_telegram_chunks(text: &str, max_chars: usize) -> Vec<String> {
    if text.chars().count() <= max_chars {
        return vec![text.to_string()];
    }
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut count = 0usize;
    for line in text.split_inclusive('\n') {
        let line_len = line.chars().count();
        if count + line_len > max_chars && !current.is_empty() {
            chunks.push(std::mem::take(&mut current));
            count = 0;
        }
        if line_len > max_chars {
            for ch in line.chars() {
                current.push(ch);
                count += 1;
                if count >= max_chars {
                    chunks.push(std::mem::take(&mut current));
                    count = 0;
                }
            }
        } else {
            current.push_str(line);
            count += line_len;
        }
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

/// Splits Markdown text into chunks of at most `max_chars` characters while keeping
/// fenced code blocks (` ``` `) balanced across chunk boundaries.
pub fn split_markdown_chunks(text: &str, max_chars: usize) -> Vec<String> {
    if text.chars().count() <= max_chars {
        return vec![text.to_string()];
    }
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut count = 0usize;
    let mut active_fence: Option<String> = None;

    for line in text.split_inclusive('\n') {
        let line_len = line.chars().count();
        let trimmed = line.trim_start();
        let fence_toggle = trimmed.strip_prefix("```").map(|rest| rest.trim().to_string());

        // Reserve 5 chars for a possible closing "\n```" if we're inside a code fence
        let reserve = if active_fence.is_some() { 5 } else { 0 };
        if count + line_len + reserve > max_chars && !current.is_empty() {
            if let Some(ref lang) = active_fence {
                if !current.ends_with('\n') {
                    current.push('\n');
                }
                current.push_str("```");
                chunks.push(std::mem::take(&mut current));
                let reopen = if lang.is_empty() {
                    "```\n".to_string()
                } else {
                    format!("```{}\n", lang)
                };
                count = reopen.chars().count();
                current = reopen;
            } else {
                chunks.push(std::mem::take(&mut current));
                count = 0;
            }
        }

        if line_len > max_chars {
            for ch in line.chars() {
                current.push(ch);
                count += 1;
                if count + reserve >= max_chars {
                    if let Some(ref lang) = active_fence {
                        current.push_str("\n```");
                        chunks.push(std::mem::take(&mut current));
                        let reopen = if lang.is_empty() {
                            "```\n".to_string()
                        } else {
                            format!("```{}\n", lang)
                        };
                        count = reopen.chars().count();
                        current = reopen;
                    } else {
                        chunks.push(std::mem::take(&mut current));
                        count = 0;
                    }
                }
            }
        } else {
            current.push_str(line);
            count += line_len;
        }

        if let Some(lang) = fence_toggle {
            if active_fence.is_some() {
                active_fence = None;
            } else {
                active_fence = Some(lang);
            }
        }
    }

    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_long_messages_within_limit() {
        let long = "a\n".repeat(3000);
        let chunks = split_telegram_chunks(&long, 4000);
        assert!(chunks.len() >= 2);
        assert!(chunks.iter().all(|c| c.chars().count() <= 4000));
        assert_eq!(chunks.concat(), long);
    }

    #[test]
    fn inline_button_truncates_utf8_safely_to_64_bytes() {
        let long_cb = "m:".to_string() + &"я".repeat(50);
        let btn = InlineButton::new("Test", long_cb);
        assert!(btn.callback_data.len() <= 64);
    }

    #[test]
    fn deserializes_photo_document_caption_and_reply_to_message() {
        let raw = serde_json::json!({
            "update_id": 1001,
            "message": {
                "message_id": 55,
                "from": {
                    "id": 7,
                    "is_bot": false,
                    "first_name": "TestUser",
                    "username": "testuser"
                },
                "chat": { "id": 7 },
                "caption": "Check this screenshot",
                "photo": [
                    { "file_id": "small", "file_unique_id": "u1", "width": 320, "height": 240, "file_size": 1000 },
                    { "file_id": "large", "file_unique_id": "u2", "width": 1280, "height": 720, "file_size": 45000 }
                ],
                "reply_to_message": {
                    "message_id": 54,
                    "from": { "id": 1, "is_bot": true, "first_name": "Bot" },
                    "chat": { "id": 7 },
                    "text": "Send me the error log"
                }
            }
        });

        let upd: TgUpdate = serde_json::from_value(raw).unwrap();
        let msg = upd.message.unwrap();
        assert_eq!(msg.caption.as_deref(), Some("Check this screenshot"));
        let best = select_best_photo(msg.photo.as_deref().unwrap()).unwrap();
        assert_eq!(best.file_id, "large");
        let reply = msg.reply_to_message.as_deref().unwrap();
        assert_eq!(reply.message_id, 54);
        assert_eq!(reply.text.as_deref(), Some("Send me the error log"));
        assert!(reply.from.as_ref().unwrap().is_bot);
    }

    #[test]
    fn select_best_photo_prefers_largest_resolution_then_size() {
        let photos = vec![
            TgPhotoSize {
                file_id: "mid".into(),
                file_unique_id: "u1".into(),
                width: 800,
                height: 600,
                file_size: Some(20_000),
            },
            TgPhotoSize {
                file_id: "hd".into(),
                file_unique_id: "u2".into(),
                width: 1920,
                height: 1080,
                file_size: Some(90_000),
            },
            TgPhotoSize {
                file_id: "thumb".into(),
                file_unique_id: "u3".into(),
                width: 90,
                height: 90,
                file_size: Some(1_500),
            },
        ];
        assert_eq!(select_best_photo(&photos).unwrap().file_id, "hd");
        assert!(select_best_photo(&[]).is_none());
    }

    #[test]
    fn deserializes_voice_and_audio_messages() {
        let voice_raw = serde_json::json!({
            "update_id": 2001,
            "message": {
                "message_id": 80,
                "from": { "id": 7, "is_bot": false, "first_name": "TestUser" },
                "chat": { "id": 7 },
                "voice": {
                    "file_id": "voice_123",
                    "file_unique_id": "vu_1",
                    "duration": 14,
                    "mime_type": "audio/ogg",
                    "file_size": 24500
                }
            }
        });
        let upd: TgUpdate = serde_json::from_value(voice_raw).unwrap();
        let voice = upd.message.unwrap().voice.unwrap();
        assert_eq!(voice.file_id, "voice_123");
        assert_eq!(voice.duration, 14);
        assert_eq!(voice.mime_type.as_deref(), Some("audio/ogg"));
        assert_eq!(voice.file_size, Some(24500));

        let audio_raw = serde_json::json!({
            "update_id": 2002,
            "message": {
                "message_id": 81,
                "from": { "id": 7, "is_bot": false, "first_name": "TestUser" },
                "chat": { "id": 7 },
                "caption": "Summarize this memo",
                "audio": {
                    "file_id": "audio_456",
                    "file_unique_id": "au_2",
                    "duration": 95,
                    "performer": "Speaker",
                    "title": "Standup",
                    "file_name": "standup.m4a",
                    "mime_type": "audio/mp4",
                    "file_size": 120000
                }
            }
        });
        let upd2: TgUpdate = serde_json::from_value(audio_raw).unwrap();
        let msg2 = upd2.message.unwrap();
        assert_eq!(msg2.caption.as_deref(), Some("Summarize this memo"));
        let audio = msg2.audio.unwrap();
        assert_eq!(audio.file_id, "audio_456");
        assert_eq!(audio.duration, 95);
        assert_eq!(audio.title.as_deref(), Some("Standup"));
        assert_eq!(audio.file_name.as_deref(), Some("standup.m4a"));
    }

    #[test]
    fn deserializes_forum_topic_message_thread_id() {
        let raw = serde_json::json!({
            "update_id": 3001,
            "message": {
                "message_id": 90,
                "message_thread_id": 4242,
                "is_topic_message": true,
                "from": { "id": 7, "is_bot": false, "first_name": "TestUser" },
                "chat": { "id": -1001234567890_i64 },
                "text": "hello from topic"
            }
        });
        let upd: TgUpdate = serde_json::from_value(raw).unwrap();
        let msg = upd.message.unwrap();
        assert_eq!(msg.message_thread_id, Some(4242));
        assert!(msg.is_topic_message);
        assert_eq!(msg.topic_id(), Some(4242));

        let plain = serde_json::json!({
            "update_id": 3002,
            "message": {
                "message_id": 91,
                "from": { "id": 7, "is_bot": false },
                "chat": { "id": 7 },
                "text": "plain dm"
            }
        });
        let upd2: TgUpdate = serde_json::from_value(plain).unwrap();
        let msg2 = upd2.message.unwrap();
        assert_eq!(msg2.topic_id(), None);
        assert!(!msg2.is_topic_message);
    }

    #[test]
    fn redact_secret_scrubs_bot_token_from_error_text() {
        let token = "123456:TEST_BOT_SECRET_TOKEN";
        let raw = format!(
            "error sending request for url (https://api.telegram.org/bot{}/getUpdates): timed out",
            token
        );
        let scrubbed = redact_secret(&raw, token);
        assert!(!scrubbed.contains(token));
        assert!(scrubbed.contains("bot<redacted>/getUpdates"));
        assert_eq!(redact_secret("plain error", ""), "plain error");
    }

    #[test]
    fn deserializes_media_group_id_for_photo_albums() {
        let raw = serde_json::json!({
            "update_id": 4001,
            "message": {
                "message_id": 120,
                "media_group_id": "1398471234567890",
                "from": { "id": 7, "is_bot": false },
                "chat": { "id": 7 },
                "caption": "Compare these two",
                "photo": [
                    { "file_id": "p1", "file_unique_id": "u1", "width": 1280, "height": 720, "file_size": 50000 }
                ]
            }
        });
        let upd: TgUpdate = serde_json::from_value(raw).unwrap();
        let msg = upd.message.unwrap();
        assert_eq!(msg.media_group_id.as_deref(), Some("1398471234567890"));
        assert_eq!(msg.caption.as_deref(), Some("Compare these two"));
    }

    #[test]
    fn split_markdown_chunks_keeps_code_fences_balanced() {
        let mut md = String::from("```rust\n");
        for i in 0..40 {
            md.push_str(&format!("let value_{} = {};\n", i, i * 2));
        }
        md.push_str("```\nAfter code.");

        let chunks = split_markdown_chunks(&md, 300);
        assert!(chunks.len() >= 2);
        for chunk in &chunks {
            let fence_count = chunk.matches("```").count();
            assert_eq!(
                fence_count % 2,
                0,
                "unbalanced code fence in chunk: {}",
                chunk
            );
        }
        assert!(chunks[1].starts_with("```rust\n"));
        assert!(chunks.last().unwrap().contains("After code."));
    }

    #[test]
    fn deserializes_stopped_message_generation_update() {
        let raw = serde_json::json!({
            "update_id": 5001,
            "stopped_message_generation": {
                "chat": { "id": 7 },
                "message_thread_id": 42,
                "draft_id": 999123
            }
        });
        let upd: TgUpdate = serde_json::from_value(raw).unwrap();
        let stopped = upd.stopped_message_generation.unwrap();
        assert_eq!(stopped.chat.id, 7);
        assert_eq!(stopped.topic_id(), Some(42));
        assert_eq!(stopped.draft_id, 999123);
    }
}
