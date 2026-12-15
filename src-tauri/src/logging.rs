//! Rotating file logger for Veron.
//!
//! On Windows desktop builds (`windows_subsystem = "windows"`), stdout/stderr are
//! detached, so without a file sink all diagnostics vanish. This module writes
//! logs to `<data_dir>/logs/veron.log` with bounded size-based rotation (5 MiB
//! per file, up to 3 rotated files) while still printing to stderr in console /
//! daemon mode.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
const MAX_ROTATED_FILES: usize = 3;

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

/// Initializes tracing with both a rotating file layer in `<logs_dir>/veron.log`
/// and a stderr layer for terminal/daemon sessions.
pub fn init_logging(logs_dir: &Path) {
    let _ = std::fs::create_dir_all(logs_dir);
    let _ = crate::win_platform::restrict_path_to_current_user(logs_dir);

    let log_file = logs_dir.join("veron.log");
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
}
