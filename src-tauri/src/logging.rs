//! Rotating file logger + in-memory diagnostic ring buffer for Veron.
//!
//! Writes logs to `<data_dir>/logs/veron.log` with size-based rotation (5 MiB
//! x 3) and captures recent structured events in a bounded ring buffer so the
//! desktop UI and API (`GET /api/system/logs`) can inspect errors on demand.

use chrono::Utc;
use serde::Serialize;
use std::collections::VecDeque;
use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use tracing::field::{Field, Visit};
use tracing::Subscriber;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;

const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
const MAX_ROTATED_FILES: usize = 3;
const MAX_RING_ENTRIES: usize = 600;

#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticLogEntry {
    pub ts: String,
    pub level: String,
    pub target: String,
    pub message: String,
}

static LOG_RING: OnceLock<Mutex<VecDeque<DiagnosticLogEntry>>> = OnceLock::new();
static LOG_FILE_PATH: OnceLock<PathBuf> = OnceLock::new();

fn ring() -> &'static Mutex<VecDeque<DiagnosticLogEntry>> {
    LOG_RING.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_RING_ENTRIES)))
}

fn push_ring_entry(entry: DiagnosticLogEntry) {
    if let Ok(mut guard) = ring().lock() {
        guard.push_back(entry);
        while guard.len() > MAX_RING_ENTRIES {
            guard.pop_front();
        }
    }
}

/// Records a frontend diagnostic event (e.g. `window.onerror` / `unhandledrejection`)
/// through tracing so it is captured in both `veron.log` and the in-memory ring buffer.
pub fn record_client_log(level: &str, source: &str, message: &str) {
    let clean_src: String = source.chars().take(80).collect();
    let clean_msg: String = message.chars().take(1500).collect();
    match level.trim().to_ascii_lowercase().as_str() {
        "error" => tracing::error!(target: "veron::ui", source = %clean_src, "{}", clean_msg),
        "warn" | "warning" => {
            tracing::warn!(target: "veron::ui", source = %clean_src, "{}", clean_msg)
        }
        _ => tracing::info!(target: "veron::ui", source = %clean_src, "{}", clean_msg),
    }
}

fn level_rank(level: &str) -> u8 {
    match level.trim().to_ascii_uppercase().as_str() {
        "ERROR" => 4,
        "WARN" | "WARNING" => 3,
        "INFO" => 2,
        "DEBUG" => 1,
        _ => 0,
    }
}

/// Queries recent diagnostic logs from the in-memory ring buffer (newest last).
pub fn query_logs(
    limit: usize,
    min_level: Option<&str>,
    query: Option<&str>,
) -> (Vec<DiagnosticLogEntry>, Option<String>) {
    let cap = limit.clamp(1, MAX_RING_ENTRIES);
    let min_rank = min_level
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
        .map(level_rank)
        .unwrap_or(0);
    let needle = query
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase());

    let entries = if let Ok(guard) = ring().lock() {
        let mut matched: Vec<DiagnosticLogEntry> = guard
            .iter()
            .filter(|e| level_rank(&e.level) >= min_rank)
            .filter(|e| match &needle {
                Some(q) => {
                    e.message.to_ascii_lowercase().contains(q)
                        || e.target.to_ascii_lowercase().contains(q)
                }
                None => true,
            })
            .cloned()
            .collect();
        if matched.len() > cap {
            matched = matched.split_off(matched.len() - cap);
        }
        matched
    } else {
        Vec::new()
    };

    let path = LOG_FILE_PATH
        .get()
        .map(|p| p.to_string_lossy().replace('\\', "/"));
    (entries, path)
}

#[derive(Default)]
struct MessageVisitor {
    message: String,
    fields: Vec<String>,
}

impl Visit for MessageVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            self.message = format!("{:?}", value);
        } else {
            self.fields.push(format!("{}={:?}", field.name(), value));
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = value.to_string();
        } else {
            self.fields.push(format!("{}={}", field.name(), value));
        }
    }
}

struct RingBufferLayer;

impl<S: Subscriber> Layer<S> for RingBufferLayer {
    fn on_event(&self, event: &tracing::Event<'_>, _ctx: Context<'_, S>) {
        let mut visitor = MessageVisitor::default();
        event.record(&mut visitor);
        let mut msg = visitor.message;
        if !visitor.fields.is_empty() {
            if !msg.is_empty() {
                msg.push(' ');
            }
            msg.push_str(&visitor.fields.join(" "));
        }
        let meta = event.metadata();
        push_ring_entry(DiagnosticLogEntry {
            ts: Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string(),
            level: meta.level().to_string(),
            target: meta.target().to_string(),
            message: msg.chars().take(1500).collect(),
        });
    }
}

struct RotatingFileInner {
    path: PathBuf,
    file: Option<File>,
    written: u64,
}

impl RotatingFileInner {
    fn open(path: PathBuf) -> Self {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let existing_len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if existing_len >= MAX_LOG_BYTES {
            rotate_files(&path);
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok();
        let written = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        Self {
            path,
            file,
            written,
        }
    }

    fn write_bytes(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.written + (buf.len() as u64) > MAX_LOG_BYTES {
            self.file = None;
            rotate_files(&self.path);
            self.file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.path)
                .ok();
            self.written = 0;
        }
        if let Some(ref mut f) = self.file {
            let n = f.write(buf)?;
            self.written += n as u64;
            Ok(n)
        } else {
            Ok(buf.len())
        }
    }

    fn flush_inner(&mut self) -> io::Result<()> {
        if let Some(ref mut f) = self.file {
            f.flush()?;
        }
        Ok(())
    }
}

fn rotate_files(base: &Path) {
    for idx in (1..=MAX_ROTATED_FILES).rev() {
        let dst = rotated_path(base, idx);
        let src = if idx == 1 {
            base.to_path_buf()
        } else {
            rotated_path(base, idx - 1)
        };
        if src.exists() {
            let _ = std::fs::remove_file(&dst);
            let _ = std::fs::rename(&src, &dst);
        }
    }
}

fn rotated_path(base: &Path, idx: usize) -> PathBuf {
    let mut name = base.as_os_str().to_os_string();
    name.push(format!(".{idx}"));
    PathBuf::from(name)
}

#[derive(Clone)]
struct RotatingFileMakeWriter {
    inner: Arc<Mutex<RotatingFileInner>>,
}

struct RotatingFileGuard {
    inner: Arc<Mutex<RotatingFileInner>>,
}

impl Write for RotatingFileGuard {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if let Ok(mut guard) = self.inner.lock() {
            guard.write_bytes(buf)
        } else {
            Ok(buf.len())
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Ok(mut guard) = self.inner.lock() {
            guard.flush_inner()
        } else {
            Ok(())
        }
    }
}

impl<'a> MakeWriter<'a> for RotatingFileMakeWriter {
    type Writer = RotatingFileGuard;

    fn make_writer(&'a self) -> Self::Writer {
        RotatingFileGuard {
            inner: self.inner.clone(),
        }
    }
}

/// Initializes tracing with rotating file sink (`<logs_dir>/veron.log`),
/// stderr output, and an in-memory ring buffer for live diagnostic queries.
pub fn init_logging(logs_dir: &Path) {
    let _ = std::fs::create_dir_all(logs_dir);
    let _ = crate::win_platform::restrict_path_to_current_user(logs_dir);

    let log_file = logs_dir.join("veron.log");
    let _ = LOG_FILE_PATH.set(log_file.clone());

    let writer = RotatingFileMakeWriter {
        inner: Arc::new(Mutex::new(RotatingFileInner::open(log_file))),
    };

    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));

    let file_layer = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_target(true)
        .with_writer(writer);

    let stderr_layer = tracing_subscriber::fmt::layer()
        .with_writer(io::stderr)
        .with_target(false);

    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(file_layer)
        .with(stderr_layer)
        .with(RingBufferLayer)
        .try_init();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_shifts_existing_files() {
        let dir = std::env::temp_dir().join(format!("veron_log_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let base = dir.join("veron.log");
        std::fs::write(&base, "first").unwrap();
        rotate_files(&base);
        assert!(!base.exists());
        assert_eq!(
            std::fs::read_to_string(rotated_path(&base, 1)).unwrap(),
            "first"
        );

        std::fs::write(&base, "second").unwrap();
        rotate_files(&base);
        assert_eq!(
            std::fs::read_to_string(rotated_path(&base, 1)).unwrap(),
            "second"
        );
        assert_eq!(
            std::fs::read_to_string(rotated_path(&base, 2)).unwrap(),
            "first"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ring_buffer_filters_by_level_and_query() {
        push_ring_entry(DiagnosticLogEntry {
            ts: "2026-01-01T00:00:00Z".into(),
            level: "INFO".into(),
            target: "veron::test".into(),
            message: "routine startup alpha".into(),
        });
        push_ring_entry(DiagnosticLogEntry {
            ts: "2026-01-01T00:00:01Z".into(),
            level: "ERROR".into(),
            target: "veron::test".into(),
            message: "critical failure beta".into(),
        });
        let (errs, _) = query_logs(50, Some("error"), Some("beta"));
        assert!(errs.iter().any(|e| e.message.contains("beta")));
        assert!(errs.iter().all(|e| e.level == "ERROR"));
    }
}
