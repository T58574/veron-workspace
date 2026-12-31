use axum::{
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path as StdPath, PathBuf};
use std::sync::Arc;
use tokio::io::AsyncReadExt;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

pub struct TempFileGuard(pub PathBuf);
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The limits of an archive Veron creates: its own output.
pub const MAX_ARCHIVE_ENTRIES: usize = 20_000;
pub const MAX_ARCHIVE_UNCOMPRESSED_BYTES: u64 = 1024 * 1024 * 1024; // 1 GB max uncompressed data

/// The limits of an archive Veron unpacks: somebody else's input.
///
/// Unpacking is the untrusted direction, so the limit is the stricter one and
/// it is the same everywhere — the file panel, the workspace panel and the
/// remote host.
pub const MAX_EXTRACT_ENTRIES: usize = 10_000;
pub const MAX_EXTRACT_UNCOMPRESSED_BYTES: u64 = 512 * 1024 * 1024;

pub fn build_zip_archive_to_temp_file(root: &StdPath) -> Result<PathBuf, String> {
    let canon_root = root.canonicalize().map_err(|e| e.to_string())?;
    let temp_zip_path =
        std::env::temp_dir().join(format!("veron_archive_{}.zip", uuid::Uuid::new_v4()));
    let temp_file = File::create(&temp_zip_path).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(temp_file);
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o755);

    let mut total_files: usize = 0;
    let mut total_bytes: u64 = 0;

    fn add_dir_to_zip_safe<W: Write + std::io::Seek>(
        root: &StdPath,
        current: &StdPath,
        zip: &mut ZipWriter<W>,
        options: SimpleFileOptions,
        total_files: &mut usize,
        total_bytes: &mut u64,
    ) -> Result<(), String> {
        let read_dir = std::fs::read_dir(current).map_err(|e| e.to_string())?;
        for entry in read_dir.flatten() {
            let file_type = entry.file_type().map_err(|e| e.to_string())?;
            // NEVER follow symlinks to avoid directory escaping and circular traversal
            if file_type.is_symlink() {
                continue;
            }

            let path = entry.path();
            let file_name = entry.file_name().to_string_lossy().to_string();

            // Exclude heavy dev directories
            if crate::fs_policy::excluded_dir_names().contains(&file_name.as_str()) {
                continue;
            }

            let canon_path = match path.canonicalize() {
                Ok(p) => p,
                Err(_) => continue,
            };
            if !canon_path.starts_with(root) {
                continue;
            }

            let rel_path = path
                .strip_prefix(root)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/");

            if file_type.is_dir() {
                let dir_path = format!("{}/", rel_path);
                let _ = zip.add_directory(dir_path, options);
                add_dir_to_zip_safe(root, &path, zip, options, total_files, total_bytes)?;
            } else if file_type.is_file() {
                *total_files += 1;
                if *total_files > MAX_ARCHIVE_ENTRIES {
                    return Err(format!(
                        "Archive contains too many files (max {})",
                        MAX_ARCHIVE_ENTRIES
                    ));
                }

                let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
                *total_bytes = total_bytes.saturating_add(meta.len());
                if *total_bytes > MAX_ARCHIVE_UNCOMPRESSED_BYTES {
                    return Err(format!(
                        "Archive exceeds uncompressed size limit of {} MB",
                        MAX_ARCHIVE_UNCOMPRESSED_BYTES / (1024 * 1024)
                    ));
                }

                zip.start_file(rel_path, options)
                    .map_err(|e| e.to_string())?;
                let mut f = File::open(&path).map_err(|e| e.to_string())?;
                std::io::copy(&mut f, zip).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    if let Err(err) = add_dir_to_zip_safe(
        &canon_root,
        &canon_root,
        &mut zip,
        options,
        &mut total_files,
        &mut total_bytes,
    ) {
        let _ = std::fs::remove_file(&temp_zip_path);
        return Err(err);
    }

    if let Err(err) = zip.finish().map_err(|e| e.to_string()) {
        let _ = std::fs::remove_file(&temp_zip_path);
        return Err(err);
    }

    Ok(temp_zip_path)
}

fn sanitize_disposition_filename(filename: &str) -> String {
    let cleaned: String = filename
        .chars()
        .filter(|c| !matches!(c, '"' | '\r' | '\n' | '/' | '\\') && !c.is_control())
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "download.bin".to_string()
    } else {
        trimmed.to_string()
    }
}

fn content_disposition_header(filename: &str) -> HeaderValue {
    let safe = sanitize_disposition_filename(filename);
    let val = format!("attachment; filename=\"{}\"", safe);
    HeaderValue::from_str(&val)
        .unwrap_or_else(|_| HeaderValue::from_static("attachment; filename=\"download.bin\""))
}

pub fn extract_zip_archive_safe(
    temp_zip_path: &StdPath,
    target_dir: &StdPath,
    max_files: usize,
    max_uncompressed_bytes: u64,
) -> Result<(usize, String), String> {
    let zip_file = File::open(temp_zip_path).map_err(|e| e.to_string())?;
    let mut archive = match ZipArchive::new(zip_file) {
        Ok(a) => a,
        Err(e) => return Err(format!("Corrupt or invalid ZIP archive: {}", e)),
    };

    if archive.len() > max_files {
        return Err(format!(
            "Archive contains too many entries (max {})",
            max_files
        ));
    }

    let canon_target = target_dir.canonicalize().map_err(|e| e.to_string())?;
    let mut extracted_count = 0;
    let mut total_decompressed: u64 = 0;

    for i in 0..archive.len() {
        let file = archive.by_index(i).map_err(|e| e.to_string())?;

        // Skip symlinks to avoid security escapes
        if file.is_symlink() {
            continue;
        }

        let Ok(raw_path) = file.mangled_name() else {
            continue;
        };
        let raw_str = raw_path.to_string_lossy();
        if raw_str.contains(':') || raw_str.starts_with('/') || raw_str.starts_with('\\') {
            continue;
        }

        // Strict Zip Slip protection
        let dest_path = canon_target.join(&raw_path);
        if !dest_path.starts_with(&canon_target) {
            continue;
        }

        if file.is_dir() {
            let _ = std::fs::create_dir_all(&dest_path);
        } else {
            if let Some(p) = dest_path.parent() {
                std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
                let canon_parent = p.canonicalize().map_err(|e| e.to_string())?;
                if !canon_parent.starts_with(&canon_target) {
                    continue;
                }
            }

            if let Ok(meta) = std::fs::symlink_metadata(&dest_path) {
                if meta.file_type().is_symlink() {
                    continue;
                }
            }

            let remaining = max_uncompressed_bytes.saturating_sub(total_decompressed);
            let mut outfile = File::create(&dest_path).map_err(|e| e.to_string())?;
            let mut bounded = file.take(remaining.saturating_add(1));
            let written = match std::io::copy(&mut bounded, &mut outfile) {
                Ok(n) => n,
                Err(e) => {
                    drop(outfile);
                    let _ = std::fs::remove_file(&dest_path);
                    return Err(e.to_string());
                }
            };
            total_decompressed = total_decompressed.saturating_add(written);
            if total_decompressed > max_uncompressed_bytes {
                drop(outfile);
                let _ = std::fs::remove_file(&dest_path);
                return Err(format!(
                    "Archive exceeds maximum uncompressed size limit of {} MB",
                    max_uncompressed_bytes / (1024 * 1024)
                ));
            }
            extracted_count += 1;
        }
    }

    Ok((
        extracted_count,
        format!(
            "Unpacked {} files to {}",
            extracted_count,
            target_dir.display()
        ),
    ))
}

pub async fn stream_temp_file_response(
    temp_path: PathBuf,
    filename: &str,
) -> Result<Response, StatusCode> {
    let tokio_file = tokio::fs::File::open(&temp_path)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let content_type = if filename.ends_with(".zip") {
        "application/zip"
    } else {
        "application/octet-stream"
    };

    let guard = Arc::new(TempFileGuard(temp_path));
    let stream = futures::stream::unfold((tokio_file, guard), |(mut file, guard)| async move {
        let mut buf = vec![0u8; 64 * 1024];
        match file.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((
                    Ok::<_, std::io::Error>(axum::body::Bytes::from(buf)),
                    (file, guard),
                ))
            }
            Err(e) => Some((Err(e), (file, guard))),
        }
    });

    let content_disposition = content_disposition_header(filename);
    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_str(content_type)
                    .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
            ),
            (header::CONTENT_DISPOSITION, content_disposition),
        ],
        axum::body::Body::from_stream(stream),
    )
        .into_response())
}

pub async fn stream_temp_zip_response(
    temp_path: PathBuf,
    filename: &str,
) -> Result<Response, StatusCode> {
    stream_temp_file_response(temp_path, filename).await
}

pub async fn stream_local_file_response(
    file_path: &StdPath,
    filename: &str,
) -> Result<Response, StatusCode> {
    let tokio_file = tokio::fs::File::open(file_path)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let content_type = mime_guess::from_path(filename)
        .first_raw()
        .unwrap_or("application/octet-stream");

    let stream = futures::stream::unfold(tokio_file, |mut file| async move {
        let mut buf = vec![0u8; 64 * 1024];
        match file.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((Ok::<_, std::io::Error>(axum::body::Bytes::from(buf)), file))
            }
            Err(e) => Some((Err(e), file)),
        }
    });

    let content_disposition = content_disposition_header(filename);
    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_str(content_type)
                    .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
            ),
            (header::CONTENT_DISPOSITION, content_disposition),
        ],
        axum::body::Body::from_stream(stream),
    )
        .into_response())
}
