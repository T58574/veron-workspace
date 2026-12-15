use super::manager::SessionManager;
use crate::captures::{
    calculate_relative_path, detect_image_extension, format_capture_path, sanitize_filename,
    strip_extended_prefix, sync_capture_to_remote, CaptureItemDto, SavedCapture,
};
use std::path::PathBuf;
use tracing::info;

impl SessionManager {
    pub fn open_captures_in_explorer(&self) -> Result<(), String> {
        crate::open_folder::reveal_folder(&self.paths.captures())
    }

    /// Opens the folder the built-in browser writes its downloads to.
    pub fn open_downloads_in_explorer(&self) -> Result<(), String> {
        crate::open_folder::reveal_folder(&self.paths.downloads())
    }

    pub fn get_captures_dir(&self) -> PathBuf {
        self.paths.captures().clone()
    }

    pub fn save_single_image(
        &self,
        base64_data: &str,
        custom_name: Option<&str>,
        session_id: Option<&str>,
    ) -> Result<(SavedCapture, Vec<u8>), String> {
        let captures = self.paths.captures();
        let _ = std::fs::create_dir_all(&captures);

        let (header, clean_base64) = if let Some(idx) = base64_data.find(',') {
            (&base64_data[..idx], &base64_data[idx + 1..])
        } else {
            ("", base64_data)
        };

        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(clean_base64.trim())
            .map_err(|e| format!("Failed to decode base64: {}", e))?;

        let detected_ext = detect_image_extension(header, &bytes);
        let timestamp = chrono::Local::now().format("%d%m%Y_%3f");

        let filename = if let Some(orig_name) = custom_name {
            let clean_orig = sanitize_filename(orig_name);
            if clean_orig.is_empty()
                || clean_orig.starts_with("screenshot")
                || clean_orig.starts_with("img_")
            {
                format!("screenshot_{}.{}", timestamp, detected_ext)
            } else if clean_orig.contains('.') {
                format!("img_{}_{}", timestamp, clean_orig)
            } else {
                format!("img_{}_{}.{}", timestamp, clean_orig, detected_ext)
            }
        } else {
            format!("screenshot_{}.{}", timestamp, detected_ext)
        };

        let target_path = self.paths.captures().join(&filename);

        std::fs::write(&target_path, &bytes)
            .map_err(|e| format!("Failed to save image file: {}", e))?;
        let _ = crate::win_platform::restrict_path_to_current_user(&target_path);

        let full_path_buf = target_path
            .canonicalize()
            .unwrap_or_else(|_| target_path.clone());
        let full_path_str = strip_extended_prefix(&full_path_buf)
            .to_string_lossy()
            .replace('\\', "/");

        let base_dir = session_id
            .and_then(|sid| self.sessions.read().get(sid).map(|s| PathBuf::from(&s.cwd)))
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));

        let relative_path = calculate_relative_path(&base_dir, &target_path);

        info!(
            "Saved capture: full={}, relative={}",
            full_path_str, relative_path
        );

        Ok((
            SavedCapture {
                file_path: full_path_str,
                relative_path,
                remote_path: None,
            },
            bytes,
        ))
    }

    pub fn get_captures_dir_str(&self) -> String {
        let captures = self.paths.captures();
        let full = captures.canonicalize().unwrap_or_else(|_| captures.clone());
        strip_extended_prefix(&full)
            .to_string_lossy()
            .replace('\\', "/")
    }

    #[cfg(test)]
    pub fn save_image_and_paste(
        &self,
        base64_data: &str,
        custom_name: Option<&str>,
        session_id: Option<&str>,
        paste_to_terminal: bool,
        path_format: Option<&str>,
    ) -> Result<SavedCapture, String> {
        self.save_image_and_paste_with_stats(
            base64_data,
            custom_name,
            session_id,
            paste_to_terminal,
            path_format,
            None,
        )
    }

    pub fn save_image_and_paste_with_stats(
        &self,
        base64_data: &str,
        custom_name: Option<&str>,
        session_id: Option<&str>,
        paste_to_terminal: bool,
        path_format: Option<&str>,
        original_size_bytes: Option<u64>,
    ) -> Result<SavedCapture, String> {
        let (mut capture, bytes) = self.save_single_image(base64_data, custom_name, session_id)?;
        let optimized_bytes = bytes.len() as u64;
        let orig_bytes = original_size_bytes
            .filter(|&n| n >= optimized_bytes)
            .unwrap_or(optimized_bytes);

        if let Some(sid) = session_id {
            if let Some(session) = self.get_session(sid) {
                if let Some(server_id) = &session.server_id {
                    if let Some(server) = self.get_server(server_id) {
                        let filename = std::path::Path::new(&capture.file_path)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("screenshot.webp");

                        match sync_capture_to_remote(&server, filename, &bytes) {
                            Ok(remote_path) => {
                                info!(
                                    "Synced capture to remote server {}: {}",
                                    server.name, remote_path
                                );
                                capture.remote_path = Some(remote_path);
                            }
                            Err(e) => {
                                tracing::warn!(
                                    "Failed to sync capture to remote server {}: {}",
                                    server.name,
                                    e
                                );
                            }
                        }
                    }
                }
            }
        }

        self.record_capture_sent_stats(orig_bytes, optimized_bytes, capture.remote_path.is_some());

        if paste_to_terminal {
            if let Some(sid) = session_id {
                let target_path = capture.remote_path.as_deref().unwrap_or(&capture.file_path);
                let formatted =
                    format_capture_path(target_path, &capture.relative_path, path_format);
                let text_to_send = format!(" {} ", formatted);
                let _ = self.write_input(sid, text_to_send.as_bytes());
            }
        }

        Ok(capture)
    }

    pub fn save_images_batch_and_paste(
        &self,
        items: &[(String, Option<String>)],
        session_id: Option<&str>,
        path_format: Option<&str>,
    ) -> Result<Vec<SavedCapture>, String> {
        let mut captures = Vec::new();

        let remote_server = session_id.and_then(|sid| {
            self.get_session(sid).and_then(|s| {
                s.server_id
                    .as_ref()
                    .and_then(|srv_id| self.get_server(srv_id))
            })
        });

        for (base64_data, orig_name) in items {
            let (mut cap, bytes) =
                self.save_single_image(base64_data, orig_name.as_deref(), session_id)?;
            let opt_len = bytes.len() as u64;
            if let Some(server) = &remote_server {
                let filename = std::path::Path::new(&cap.file_path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("screenshot.webp");
                if let Ok(remote_path) = sync_capture_to_remote(server, filename, &bytes) {
                    cap.remote_path = Some(remote_path);
                }
            }
            self.record_capture_sent_stats(opt_len, opt_len, cap.remote_path.is_some());
            captures.push(cap);
        }

        if let Some(sid) = session_id {
            if !captures.is_empty() {
                let paths: Vec<String> = captures
                    .iter()
                    .map(|c| {
                        let target = c.remote_path.as_deref().unwrap_or(&c.file_path);
                        format_capture_path(target, &c.relative_path, path_format)
                    })
                    .collect();
                let joined = format!(" {} ", paths.join(" "));
                let _ = self.write_input(sid, joined.as_bytes());
            }
        }

        Ok(captures)
    }

    pub fn get_captures_info(&self) -> (usize, u64) {
        let mut count = 0;
        let mut total_size = 0;
        let captures = self.paths.captures();
        if let Ok(entries) = std::fs::read_dir(&captures) {
            for entry in entries.flatten() {
                if let Ok(meta) = entry.metadata() {
                    if meta.is_file() {
                        count += 1;
                        total_size += meta.len();
                    }
                }
            }
        }
        (count, total_size)
    }

    pub fn clear_captures(&self) -> Result<usize, std::io::Error> {
        let mut deleted = 0;
        let captures = self.paths.captures();
        if let Ok(entries) = std::fs::read_dir(&captures) {
            for entry in entries.flatten() {
                if entry.path().is_file() && std::fs::remove_file(entry.path()).is_ok() {
                    deleted += 1;
                }
            }
        }
        Ok(deleted)
    }

    #[cfg(test)]
    pub fn cleanup_captures(
        &self,
        older_than_days: Option<u64>,
        max_total_mb: Option<u64>,
    ) -> Result<(usize, u64), std::io::Error> {
        let hours = older_than_days.map(|d| d.saturating_mul(24));
        self.cleanup_captures_by_hours(hours, max_total_mb)
    }

    pub fn cleanup_captures_by_hours(
        &self,
        older_than_hours: Option<u64>,
        max_total_mb: Option<u64>,
    ) -> Result<(usize, u64), std::io::Error> {
        let mut deleted_count = 0;
        let mut freed_bytes = 0;

        let captures = self.paths.captures();
        let entries = std::fs::read_dir(&captures)?;

        struct CaptureEntry {
            path: PathBuf,
            size: u64,
            modified: std::time::SystemTime,
        }

        let mut file_entries = Vec::new();
        let now = std::time::SystemTime::now();

        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                if let Ok(meta) = entry.metadata() {
                    let size = meta.len();
                    let modified = meta.modified().unwrap_or(now);
                    file_entries.push(CaptureEntry {
                        path,
                        size,
                        modified,
                    });
                }
            }
        }

        if let Some(hours) = older_than_hours {
            if hours > 0 {
                // Saturating: the API takes an unvalidated u64, and a huge
                // value would overflow (panicking in debug builds).
                let cutoff_secs = hours.saturating_mul(3600);
                let mut remaining = Vec::new();
                for item in file_entries {
                    let is_older = match now.duration_since(item.modified) {
                        Ok(dur) => dur.as_secs() >= cutoff_secs,
                        Err(_) => false,
                    };
                    if is_older {
                        if std::fs::remove_file(&item.path).is_ok() {
                            deleted_count += 1;
                            freed_bytes += item.size;
                        }
                    } else {
                        remaining.push(item);
                    }
                }
                file_entries = remaining;
            }
        }

        if let Some(max_mb) = max_total_mb {
            // Saturating: the API takes an unvalidated u64.
            let max_bytes = max_mb.saturating_mul(1024).saturating_mul(1024);
            let mut current_total: u64 = file_entries.iter().map(|e| e.size).sum();

            if current_total > max_bytes {
                file_entries.sort_by_key(|e| e.modified);

                for item in file_entries {
                    if current_total <= max_bytes {
                        break;
                    }
                    if std::fs::remove_file(&item.path).is_ok() {
                        deleted_count += 1;
                        freed_bytes += item.size;
                        current_total = current_total.saturating_sub(item.size);
                    }
                }
            }
        }

        Ok((deleted_count, freed_bytes))
    }

    pub fn get_capture_stats(&self) -> super::types::CaptureStats {
        self.capture_stats.read().clone()
    }

    fn save_capture_stats(&self) {
        let stats = self.capture_stats.read().clone();
        if let Err(err) = super::storage::write_json_encrypted(
            &self.paths.capture_stats_file(),
            &stats,
            &self.vault,
        ) {
            tracing::warn!("Failed to save capture stats: {}", err);
        }
    }

    pub fn record_capture_sent_stats(
        &self,
        original_bytes: u64,
        optimized_bytes: u64,
        was_remote: bool,
    ) {
        let saved = original_bytes.saturating_sub(optimized_bytes);
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        {
            let mut stats = self.capture_stats.write();
            stats.total_sent = stats.total_sent.saturating_add(1);
            if was_remote {
                stats.total_remote_sent = stats.total_remote_sent.saturating_add(1);
            }
            stats.total_original_bytes = stats.total_original_bytes.saturating_add(original_bytes);
            stats.total_optimized_bytes =
                stats.total_optimized_bytes.saturating_add(optimized_bytes);
            stats.total_saved_bytes = stats.total_saved_bytes.saturating_add(saved);

            if let Some(entry) = stats.daily.iter_mut().find(|d| d.date == today) {
                entry.sent = entry.sent.saturating_add(1);
                entry.saved_bytes = entry.saved_bytes.saturating_add(saved);
            } else {
                stats.daily.push(super::types::CaptureDailyStat {
                    date: today,
                    sent: 1,
                    saved_bytes: saved,
                });
                if stats.daily.len() > 14 {
                    let excess = stats.daily.len() - 14;
                    stats.daily.drain(0..excess);
                }
            }
        }
        self.save_capture_stats();
    }

    pub fn record_local_cleanup_stats(&self, deleted_count: u64, freed_bytes: u64) {
        {
            let mut stats = self.capture_stats.write();
            stats.local_cleaned_count = stats.local_cleaned_count.saturating_add(deleted_count);
            stats.local_cleaned_bytes = stats.local_cleaned_bytes.saturating_add(freed_bytes);
            stats.last_cleanup_ts = Some(chrono::Utc::now().timestamp());
        }
        self.save_capture_stats();
    }

    pub fn record_remote_cleanup_stats(&self, deleted_count: u64, freed_bytes: u64) {
        {
            let mut stats = self.capture_stats.write();
            stats.remote_cleaned_count = stats.remote_cleaned_count.saturating_add(deleted_count);
            stats.remote_cleaned_bytes = stats.remote_cleaned_bytes.saturating_add(freed_bytes);
            stats.last_cleanup_ts = Some(chrono::Utc::now().timestamp());
        }
        self.save_capture_stats();
    }

    pub fn list_captures(&self) -> Vec<CaptureItemDto> {
        let mut items = Vec::new();
        let captures = self.paths.captures();
        if let Ok(entries) = std::fs::read_dir(&captures) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let filename = entry.file_name().to_string_lossy().to_string();
                if filename.starts_with('.') {
                    continue;
                }
                if let Ok(meta) = entry.metadata() {
                    let size_bytes = meta.len();
                    let modified_ts = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_millis() as u64)
                        .unwrap_or(0);
                    let file_path = strip_extended_prefix(&path)
                        .to_string_lossy()
                        .replace('\\', "/");
                    let url = format!("/api/captures/file/{}", filename);
                    items.push(CaptureItemDto {
                        filename,
                        file_path,
                        size_bytes,
                        modified_ts,
                        url,
                    });
                }
            }
        }
        items.sort_by_key(|item| std::cmp::Reverse(item.modified_ts));
        items
    }

    pub fn delete_capture(&self, filename: &str) -> Result<bool, String> {
        if filename.contains("..") || filename.contains('/') || filename.contains('\\') {
            return Err("Invalid filename".to_string());
        }
        let target = self.paths.captures().join(filename);
        if !target.exists() || !target.is_file() {
            return Ok(false);
        }
        std::fs::remove_file(&target)
            .map_err(|e| format!("Failed to delete capture file: {}", e))?;
        Ok(true)
    }
}
