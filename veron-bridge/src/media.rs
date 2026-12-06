use crate::telegram::TgMessage;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub const DEFAULT_MAX_FILE_MB: u64 = 20;
pub const DEFAULT_MAX_TOTAL_MB: u64 = 256;
pub const DEFAULT_RETENTION_DAYS: u64 = 7;

const MAX_FILENAME_CHARS: usize = 96;
const MAX_REPLY_SNIPPET_CHARS: usize = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaPolicy {
    pub max_file_bytes: u64,
    pub max_total_bytes: u64,
    pub retention_days: u64,
}

impl Default for MediaPolicy {
    fn default() -> Self {
        Self {
            max_file_bytes: DEFAULT_MAX_FILE_MB * 1024 * 1024,
            max_total_bytes: DEFAULT_MAX_TOTAL_MB * 1024 * 1024,
            retention_days: DEFAULT_RETENTION_DAYS,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentKind {
    Photo,
    Document,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedAttachment {
    pub kind: AttachmentKind,
    pub path: PathBuf,
    pub display_name: String,
    pub mime_type: Option<String>,
    pub size_bytes: usize,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CleanupStats {
    pub removed_files: usize,
    pub freed_bytes: u64,
}

/// Sanitizes an untrusted filename into a safe single-component filename.
pub fn sanitize_filename(raw: &str, fallback: &str) -> String {
    let base = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim()
        .trim_matches('.');

    if base.is_empty() {
        return fallback.to_string();
    }

    let mut cleaned = String::with_capacity(base.len());
    let mut prev_underscore = false;
    for ch in base.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') {
            cleaned.push(ch);
            prev_underscore = ch == '_';
        } else if ch.is_alphanumeric() {
            cleaned.push(ch);
            prev_underscore = false;
        } else if !prev_underscore && !cleaned.is_empty() {
            cleaned.push('_');
            prev_underscore = true;
        }
    }

    let cleaned = cleaned.trim_matches(|c| c == '_' || c == '.');
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return fallback.to_string();
    }

    if cleaned.chars().count() <= MAX_FILENAME_CHARS {
        return cleaned.to_string();
    }

    // Preserve extension when truncating long filenames.
    if let Some((stem, ext)) = cleaned.rsplit_once('.') {
        if !ext.is_empty() && ext.chars().count() <= 12 {
            let max_stem = MAX_FILENAME_CHARS.saturating_sub(ext.chars().count() + 1);
            let truncated_stem: String = stem.chars().take(max_stem).collect();
            let trimmed_stem = truncated_stem.trim_end_matches('_');
            if !trimmed_stem.is_empty() {
                return format!("{}.{}", trimmed_stem, ext);
            }
        }
    }

    cleaned.chars().take(MAX_FILENAME_CHARS).collect()
}

/// Infers a safe file extension (with leading dot) from Telegram's remote path or MIME type.
pub fn infer_extension(
    remote_path: Option<&str>,
    mime_type: Option<&str>,
    fallback: &str,
) -> String {
    if let Some(path) = remote_path {
        if let Some(ext) = Path::new(path).extension().and_then(|e| e.to_str()) {
            let trimmed = ext.trim();
            if !trimmed.is_empty()
                && trimmed.len() <= 10
                && trimmed.chars().all(|c| c.is_ascii_alphanumeric())
            {
                return format!(".{}", trimmed.to_ascii_lowercase());
            }
        }
    }

    if let Some(mime) = mime_type {
        let low = mime.trim().to_ascii_lowercase();
        let mapped = match low.as_str() {
            "image/jpeg" | "image/jpg" => Some(".jpg"),
            "image/png" => Some(".png"),
            "image/webp" => Some(".webp"),
            "image/gif" => Some(".gif"),
            "application/pdf" => Some(".pdf"),
            "text/plain" => Some(".txt"),
            "text/markdown" => Some(".md"),
            "text/csv" => Some(".csv"),
            "application/json" => Some(".json"),
            "application/zip" => Some(".zip"),
            "audio/ogg" => Some(".ogg"),
            "audio/opus" => Some(".opus"),
            "audio/mpeg" | "audio/mp3" => Some(".mp3"),
            "audio/mp4" | "audio/x-m4a" => Some(".m4a"),
            "audio/wav" | "audio/x-wav" => Some(".wav"),
            "audio/flac" => Some(".flac"),
            "audio/webm" => Some(".webm"),
            _ => None,
        };
        if let Some(ext) = mapped {
            return ext.to_string();
        }
    }

    fallback.to_string()
}

/// Saves incoming attachment bytes under `media_dir` with restrictive Unix permissions.
pub fn save_incoming_file(
    media_dir: &Path,
    prefix: &str,
    message_id: i64,
    filename: &str,
    bytes: &[u8],
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(media_dir).map_err(|e| format!("Failed to create media dir: {}", e))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(media_dir, std::fs::Permissions::from_mode(0o700));
    }

    let safe_name = sanitize_filename(filename, "attachment.bin");
    let ts = chrono::Utc::now().timestamp();
    let mut path = media_dir.join(format!("{}_{}_{}_{}", prefix, ts, message_id, safe_name));
    if path.exists() {
        let short_id: String = uuid::Uuid::new_v4().to_string().chars().take(8).collect();
        path = media_dir.join(format!(
            "{}_{}_{}_{}_{}",
            prefix, ts, message_id, short_id, safe_name
        ));
    }

    std::fs::write(&path, bytes).map_err(|e| format!("Failed to write attachment: {}", e))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }

    Ok(path)
}

/// Enforces age retention and total-size cap on `media_dir`.
pub fn cleanup_media_dir(media_dir: &Path, policy: &MediaPolicy) -> CleanupStats {
    cleanup_media_dir_at(media_dir, policy, SystemTime::now())
}

fn cleanup_media_dir_at(media_dir: &Path, policy: &MediaPolicy, now: SystemTime) -> CleanupStats {
    let mut stats = CleanupStats::default();
    let Ok(entries) = std::fs::read_dir(media_dir) else {
        return stats;
    };

    let cutoff = if policy.retention_days > 0 {
        now.checked_sub(Duration::from_secs(policy.retention_days * 86_400))
    } else {
        None
    };

    let mut remaining: Vec<(PathBuf, SystemTime, u64)> = Vec::new();
    let mut total_bytes: u64 = 0;

    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let size = meta.len();
        let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);

        if let Some(limit) = cutoff {
            if mtime < limit {
                if std::fs::remove_file(&path).is_ok() {
                    stats.removed_files += 1;
                    stats.freed_bytes += size;
                }
                continue;
            }
        }

        total_bytes = total_bytes.saturating_add(size);
        remaining.push((path, mtime, size));
    }

    if policy.max_total_bytes > 0 && total_bytes > policy.max_total_bytes {
        // Delete oldest files first until total size fits under the cap.
        remaining.sort_by_key(|(_, mtime, _)| *mtime);
        for (path, _, size) in remaining {
            if total_bytes <= policy.max_total_bytes {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total_bytes = total_bytes.saturating_sub(size);
                stats.removed_files += 1;
                stats.freed_bytes += size;
            }
        }
    }

    stats
}

/// Formats quoted `reply_to_message` context for injection into the agent prompt.
pub fn format_reply_context(reply: &TgMessage) -> Option<String> {
    let raw_body = reply
        .text
        .as_deref()
        .or(reply.caption.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let body = match raw_body {
        Some(t) => truncate_chars(t, MAX_REPLY_SNIPPET_CHARS),
        None => {
            if reply.photo.as_ref().is_some_and(|p| !p.is_empty()) {
                "[photo]".to_string()
            } else if let Some(ref doc) = reply.document {
                let name = doc.file_name.as_deref().unwrap_or("file");
                format!("[document: {}]", name)
            } else if let Some(ref voice) = reply.voice {
                if voice.duration > 0 {
                    format!("[voice ({}s)]", voice.duration)
                } else {
                    "[voice]".to_string()
                }
            } else {
                let audio = reply.audio.as_ref()?;
                let label = audio
                    .title
                    .as_deref()
                    .or(audio.file_name.as_deref())
                    .unwrap_or("audio");
                format!("[audio: {}]", label)
            }
        }
    };

    let author = reply
        .from
        .as_ref()
        .map(|u| {
            if u.is_bot {
                "assistant".to_string()
            } else {
                let mut parts = Vec::new();
                if let Some(ref first) = u.first_name {
                    if !first.trim().is_empty() {
                        parts.push(first.trim());
                    }
                }
                if let Some(ref last) = u.last_name {
                    if !last.trim().is_empty() {
                        parts.push(last.trim());
                    }
                }
                if !parts.is_empty() {
                    parts.join(" ")
                } else if let Some(ref uname) = u.username {
                    format!("@{}", uname.trim())
                } else {
                    "user".to_string()
                }
            }
        })
        .unwrap_or_else(|| "user".to_string());

    Some(format!(
        "[Replying to message from {} (id {}): {}]",
        author, reply.message_id, body
    ))
}

/// Composes the final prompt sent to `agy`, combining reply context, attachment metadata/path, and user text.
pub fn compose_agent_prompt(
    user_text: &str,
    reply_context: Option<&str>,
    attachment: Option<&SavedAttachment>,
) -> String {
    let slice = attachment.map(std::slice::from_ref).unwrap_or(&[]);
    compose_agent_prompt_multi(user_text, reply_context, slice)
}

/// Composes the final prompt sent to `agy` with zero, one, or multiple attachments (e.g. photo albums).
pub fn compose_agent_prompt_multi(
    user_text: &str,
    reply_context: Option<&str>,
    attachments: &[SavedAttachment],
) -> String {
    let mut sections: Vec<String> = Vec::new();

    if let Some(ctx) = reply_context.map(str::trim).filter(|s| !s.is_empty()) {
        sections.push(ctx.to_string());
    }

    if !attachments.is_empty() {
        let mut att_lines: Vec<String> = Vec::with_capacity(attachments.len());
        for att in attachments {
            let kind_label = match att.kind {
                AttachmentKind::Photo => "photo",
                AttachmentKind::Document => "document",
            };
            let meta = match att.mime_type.as_deref().filter(|m| !m.trim().is_empty()) {
                Some(mime) => format!("{}, {} bytes", mime, att.size_bytes),
                None => format!("{} bytes", att.size_bytes),
            };
            att_lines.push(format!(
                "[Attached {}: {} ({}) saved at: {}]",
                kind_label,
                att.display_name,
                meta,
                att.path.display()
            ));
        }
        sections.push(att_lines.join("\n"));
    }

    let trimmed = user_text.trim();
    if !trimmed.is_empty() {
        sections.push(trimmed.to_string());
    } else if attachments.len() == 1 {
        let att = &attachments[0];
        let default_prompt = match att.kind {
            AttachmentKind::Photo => "Please inspect the attached image.".to_string(),
            AttachmentKind::Document => {
                format!("Please inspect the attached file `{}`.", att.display_name)
            }
        };
        sections.push(default_prompt);
    } else if attachments.len() > 1 {
        let all_photos = attachments.iter().all(|a| a.kind == AttachmentKind::Photo);
        let default_prompt = if all_photos {
            format!("Please inspect the {} attached images.", attachments.len())
        } else {
            format!("Please inspect the {} attached files.", attachments.len())
        };
        sections.push(default_prompt);
    }

    sections.join("\n\n")
}

/// Composes the final prompt sent to `agy` for a transcribed voice or audio message.
pub fn compose_voice_prompt(
    transcript: &str,
    caption: &str,
    reply_context: Option<&str>,
    is_voice_note: bool,
    duration_secs: u32,
) -> String {
    let mut sections: Vec<String> = Vec::new();

    if let Some(ctx) = reply_context.map(str::trim).filter(|s| !s.is_empty()) {
        sections.push(ctx.to_string());
    }

    let kind = if is_voice_note { "Voice" } else { "Audio" };
    let header = if duration_secs > 0 {
        format!("[{} message ({}s) transcript]", kind, duration_secs)
    } else {
        format!("[{} message transcript]", kind)
    };
    sections.push(format!("{}\n{}", header, transcript.trim()));

    let trimmed_caption = caption.trim();
    if !trimmed_caption.is_empty() {
        sections.push(trimmed_caption.to_string());
    }

    sections.join("\n\n")
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let prefix: String = text.chars().take(max_chars).collect();
    format!("{}…", prefix)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::{TgAudio, TgChat, TgDocument, TgPhotoSize, TgUser, TgVoice};

    fn make_msg(id: i64, text: Option<&str>) -> TgMessage {
        TgMessage {
            message_id: id,
            message_thread_id: None,
            is_topic_message: false,
            from: Some(TgUser {
                id: 42,
                is_bot: false,
                first_name: Some("Alice".to_string()),
                last_name: None,
                username: None,
            }),
            chat: TgChat { id: 100 },
            text: text.map(String::from),
            caption: None,
            media_group_id: None,
            photo: None,
            document: None,
            voice: None,
            audio: None,
            reply_to_message: None,
        }
    }

    #[test]
    fn sanitize_filename_strips_traversal_and_unsafe_chars() {
        assert_eq!(
            sanitize_filename("../../etc/passwd", "fallback.bin"),
            "passwd"
        );
        assert_eq!(
            sanitize_filename("C:\\Users\\test\\my report (final).pdf", "fallback.bin"),
            "my_report_final_.pdf".trim_matches('_')
        );
        assert_eq!(sanitize_filename("...", "fallback.bin"), "fallback.bin");
        assert_eq!(sanitize_filename("   ", "fallback.bin"), "fallback.bin");
    }

    #[test]
    fn sanitize_filename_preserves_extension_when_truncating() {
        let long = format!("{}.json", "a".repeat(150));
        let sanitized = sanitize_filename(&long, "fallback.bin");
        assert!(sanitized.chars().count() <= MAX_FILENAME_CHARS);
        assert!(sanitized.ends_with(".json"));
    }

    #[test]
    fn infer_extension_prefers_remote_path_then_mime_then_fallback() {
        assert_eq!(
            infer_extension(Some("photos/file_12.PNG"), Some("image/jpeg"), ".bin"),
            ".png"
        );
        assert_eq!(
            infer_extension(Some("documents/noext"), Some("application/pdf"), ".bin"),
            ".pdf"
        );
        assert_eq!(infer_extension(None, None, ".jpg"), ".jpg");
    }

    #[test]
    fn save_incoming_file_writes_bytes_and_handles_collisions() {
        let dir = std::env::temp_dir().join(format!("vb_media_{}", uuid::Uuid::new_v4()));
        let p1 = save_incoming_file(&dir, "img", 10, "photo.jpg", b"hello").unwrap();
        let p2 = save_incoming_file(&dir, "img", 10, "photo.jpg", b"world").unwrap();
        assert_ne!(p1, p2);
        assert_eq!(std::fs::read(&p1).unwrap(), b"hello");
        assert_eq!(std::fs::read(&p2).unwrap(), b"world");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn cleanup_media_dir_enforces_total_size_cap_oldest_first() {
        let dir = std::env::temp_dir().join(format!("vb_clean_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let f1 = dir.join("old.bin");
        let f2 = dir.join("mid.bin");
        let f3 = dir.join("new.bin");
        std::fs::write(&f1, vec![1u8; 60]).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(&f2, vec![2u8; 60]).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(&f3, vec![3u8; 60]).unwrap();

        let policy = MediaPolicy {
            max_file_bytes: 1024,
            max_total_bytes: 100,
            retention_days: 0,
        };
        let stats = cleanup_media_dir(&dir, &policy);
        assert_eq!(stats.removed_files, 2);
        assert_eq!(stats.freed_bytes, 120);
        assert!(!f1.exists());
        assert!(!f2.exists());
        assert!(f3.exists());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn cleanup_media_dir_removes_expired_files() {
        let dir = std::env::temp_dir().join(format!("vb_age_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let f1 = dir.join("sample.bin");
        std::fs::write(&f1, vec![7u8; 32]).unwrap();

        let policy = MediaPolicy {
            max_file_bytes: 1024,
            max_total_bytes: 0,
            retention_days: 1,
        };
        let future = SystemTime::now() + Duration::from_secs(2 * 86_400);
        let stats = cleanup_media_dir_at(&dir, &policy, future);
        assert_eq!(stats.removed_files, 1);
        assert_eq!(stats.freed_bytes, 32);
        assert!(!f1.exists());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn format_reply_context_handles_bot_user_and_media_placeholders() {
        let mut bot_msg = make_msg(77, Some("Previous answer"));
        bot_msg.from.as_mut().unwrap().is_bot = true;
        assert_eq!(
            format_reply_context(&bot_msg).as_deref(),
            Some("[Replying to message from assistant (id 77): Previous answer]")
        );

        let mut photo_msg = make_msg(88, None);
        photo_msg.photo = Some(vec![TgPhotoSize {
            file_id: "p1".into(),
            file_unique_id: "u1".into(),
            width: 800,
            height: 600,
            file_size: Some(1234),
        }]);
        assert_eq!(
            format_reply_context(&photo_msg).as_deref(),
            Some("[Replying to message from Alice (id 88): [photo]]")
        );

        let mut doc_msg = make_msg(99, None);
        doc_msg.document = Some(TgDocument {
            file_id: "d1".into(),
            file_unique_id: "u2".into(),
            file_name: Some("spec.pdf".into()),
            mime_type: Some("application/pdf".into()),
            file_size: Some(5000),
        });
        assert_eq!(
            format_reply_context(&doc_msg).as_deref(),
            Some("[Replying to message from Alice (id 99): [document: spec.pdf]]")
        );
    }

    #[test]
    fn compose_agent_prompt_combines_reply_attachment_and_caption() {
        let att = SavedAttachment {
            kind: AttachmentKind::Document,
            path: PathBuf::from("/tmp/doc_1_2_notes.txt"),
            display_name: "notes.txt".to_string(),
            mime_type: Some("text/plain".to_string()),
            size_bytes: 42,
        };
        let prompt = compose_agent_prompt(
            "Summarize this",
            Some("[Replying to message from assistant (id 12): Hello]"),
            Some(&att),
        );
        assert!(prompt.contains("[Replying to message from assistant (id 12): Hello]"));
        assert!(prompt.contains(
            "[Attached document: notes.txt (text/plain, 42 bytes) saved at: /tmp/doc_1_2_notes.txt]"
        ));
        assert!(prompt.ends_with("Summarize this"));
    }

    #[test]
    fn compose_agent_prompt_supplies_default_instruction_when_caption_empty() {
        let att = SavedAttachment {
            kind: AttachmentKind::Photo,
            path: PathBuf::from("/tmp/img_1_2_photo.jpg"),
            display_name: "photo.jpg".to_string(),
            mime_type: Some("image/jpeg".to_string()),
            size_bytes: 1024,
        };
        let prompt = compose_agent_prompt("", None, Some(&att));
        assert!(prompt.contains("[Attached photo: photo.jpg"));
        assert!(prompt.ends_with("Please inspect the attached image."));
    }

    #[test]
    fn compose_agent_prompt_multi_combines_photo_album() {
        let atts = vec![
            SavedAttachment {
                kind: AttachmentKind::Photo,
                path: PathBuf::from("/tmp/photo_1.jpg"),
                display_name: "photo_1.jpg".to_string(),
                mime_type: Some("image/jpeg".to_string()),
                size_bytes: 11_000,
            },
            SavedAttachment {
                kind: AttachmentKind::Photo,
                path: PathBuf::from("/tmp/photo_2.jpg"),
                display_name: "photo_2.jpg".to_string(),
                mime_type: Some("image/jpeg".to_string()),
                size_bytes: 22_000,
            },
        ];
        let with_caption = compose_agent_prompt_multi("Compare these", None, &atts);
        assert!(with_caption.contains("/tmp/photo_1.jpg"));
        assert!(with_caption.contains("/tmp/photo_2.jpg"));
        assert!(with_caption.ends_with("Compare these"));

        let no_caption = compose_agent_prompt_multi("", None, &atts);
        assert!(no_caption.ends_with("Please inspect the 2 attached images."));
    }

    #[test]
    fn format_reply_context_handles_voice_and_audio() {
        let mut voice_msg = make_msg(101, None);
        voice_msg.voice = Some(TgVoice {
            file_id: "v1".into(),
            file_unique_id: "vu1".into(),
            duration: 12,
            mime_type: Some("audio/ogg".into()),
            file_size: Some(4096),
        });
        assert_eq!(
            format_reply_context(&voice_msg).as_deref(),
            Some("[Replying to message from Alice (id 101): [voice (12s)]]")
        );

        let mut audio_msg = make_msg(102, None);
        audio_msg.audio = Some(TgAudio {
            file_id: "a1".into(),
            file_unique_id: "au1".into(),
            duration: 60,
            performer: None,
            title: Some("Standup".into()),
            file_name: Some("standup.mp3".into()),
            mime_type: Some("audio/mpeg".into()),
            file_size: Some(90000),
        });
        assert_eq!(
            format_reply_context(&audio_msg).as_deref(),
            Some("[Replying to message from Alice (id 102): [audio: Standup]]")
        );
    }

    #[test]
    fn compose_voice_prompt_combines_reply_transcript_and_caption() {
        let prompt = compose_voice_prompt(
            "Check disk usage on the server",
            "Focus on /var",
            Some("[Replying to message from assistant (id 5): Ready]"),
            true,
            9,
        );
        assert!(prompt.contains("[Replying to message from assistant (id 5): Ready]"));
        assert!(prompt.contains("[Voice message (9s) transcript]\nCheck disk usage on the server"));
        assert!(prompt.ends_with("Focus on /var"));

        let audio_prompt = compose_voice_prompt("Meeting summary", "", None, false, 0);
        assert_eq!(audio_prompt, "[Audio message transcript]\nMeeting summary");
    }
}
