use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedCapture {
    pub file_path: String,
    pub relative_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureItemDto {
    pub filename: String,
    pub file_path: String,
    pub size_bytes: u64,
    pub modified_ts: u64,
    pub url: String,
}

pub fn strip_extended_prefix(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        path.to_path_buf()
    }
}

pub fn detect_image_extension(header: &str, bytes: &[u8]) -> &'static str {
    // 1. Detect by magic bytes
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return "png";
    }
    if bytes.starts_with(b"\xff\xd8\xff") {
        return "jpg";
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return "gif";
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return "webp";
    }
    if bytes.starts_with(b"BM") {
        return "bmp";
    }

    // 2. Fallback to header inspection
    let h_lower = header.to_lowercase();
    if h_lower.contains("image/png") {
        "png"
    } else if h_lower.contains("image/jpeg") || h_lower.contains("image/jpg") {
        "jpg"
    } else if h_lower.contains("image/gif") {
        "gif"
    } else if h_lower.contains("image/webp") {
        "webp"
    } else if h_lower.contains("image/bmp") {
        "bmp"
    } else if h_lower.contains("image/svg+xml") || bytes.starts_with(b"<svg") {
        "svg"
    } else {
        "png"
    }
}

pub fn sanitize_filename(name: &str) -> String {
    let file_name = Path::new(name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(name);

    let clean: String = file_name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = clean.trim_matches(|c| c == '_' || c == '.');
    if trimmed.is_empty() {
        "image".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn calculate_relative_path(base: &Path, target: &Path) -> String {
    let base_canon = base.canonicalize().unwrap_or_else(|_| base.to_path_buf());
    let target_canon = target
        .canonicalize()
        .unwrap_or_else(|_| target.to_path_buf());

    let clean_base = strip_extended_prefix(&base_canon);
    let clean_target = strip_extended_prefix(&target_canon);

    // If target is directly inside base directory
    if let Ok(rel) = clean_target.strip_prefix(&clean_base) {
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if rel_str.is_empty() {
            return ".".to_string();
        }
        if rel_str.starts_with('.') {
            return rel_str;
        } else {
            return format!("./{}", rel_str);
        }
    }

    // Compute relative path across branches
    let base_comps: Vec<_> = clean_base.components().collect();
    let target_comps: Vec<_> = clean_target.components().collect();

    let mut common_prefix = 0;
    while common_prefix < base_comps.len()
        && common_prefix < target_comps.len()
        && base_comps[common_prefix] == target_comps[common_prefix]
    {
        common_prefix += 1;
    }

    // If no common prefix (different drive letters on Windows), return full target path
    if common_prefix == 0 {
        return clean_target.to_string_lossy().replace('\\', "/");
    }

    let up_levels = base_comps.len() - common_prefix;
    let mut rel_parts = Vec::new();

    rel_parts.resize(up_levels, "..");

    for comp in &target_comps[common_prefix..] {
        rel_parts.push(comp.as_os_str().to_str().unwrap_or(""));
    }

    let joined = rel_parts.join("/");
    if joined.starts_with('.') {
        joined
    } else {
        format!("./{}", joined)
    }
}

pub fn format_capture_path(file_path: &str, relative_path: &str, format: Option<&str>) -> String {
    match format.unwrap_or("absolute") {
        "relative" => {
            if relative_path.contains(' ') {
                format!("\"{}\"", relative_path)
            } else {
                relative_path.to_string()
            }
        }
        "markdown" => {
            // If path already starts with forward slash (e.g. Linux path /root/...), use file://
            if file_path.starts_with('/') {
                format!("![screenshot](file://{})", file_path)
            } else {
                format!(
                    "![screenshot](file:///{})",
                    file_path.trim_start_matches('/')
                )
            }
        }
        _ => {
            if file_path.contains(' ') {
                format!("\"{}\"", file_path)
            } else {
                file_path.to_string()
            }
        }
    }
}

/**
 * Synchronizes an optimized capture file to a remote server over SSH.
 * Uses an SSH pipe with `mkdir -p <dir> && cat > <dir>/<filename>` for zero temporary file overhead.
 * Returns the absolute remote Linux path.
 */
pub fn sync_capture_to_remote(
    server: &crate::session::RemoteServer,
    filename: &str,
    bytes: &[u8],
) -> Result<String, String> {
    let mut cmd = crate::ssh::SshOptions::one_shot(5).base_command(server);

    // Determine target directory on remote machine
    let (remote_dir, absolute_path) = if let Some(cwd) = &server.default_cwd {
        let trimmed = cwd.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            (
                format!("{}/.veron/captures", trimmed),
                format!("{}/.veron/captures/{}", trimmed, filename),
            )
        } else if server.user == "root" {
            (
                "/root/.veron/captures".to_string(),
                format!("/root/.veron/captures/{}", filename),
            )
        } else {
            (
                format!("/home/{}/.veron/captures", server.user),
                format!("/home/{}/.veron/captures/{}", server.user, filename),
            )
        }
    } else if server.user == "root" {
        (
            "/root/.veron/captures".to_string(),
            format!("/root/.veron/captures/{}", filename),
        )
    } else {
        (
            format!("/home/{}/.veron/captures", server.user),
            format!("/home/{}/.veron/captures/{}", server.user, filename),
        )
    };

    use base64::Engine;
    let b64_dir = base64::engine::general_purpose::STANDARD.encode(remote_dir.as_bytes());
    let b64_file = base64::engine::general_purpose::STANDARD.encode(filename.as_bytes());
    let python_code = format!(
        r#"import os, sys, base64
os.umask(0o077)
d = base64.b64decode('{b64_dir}').decode('utf-8', 'ignore')
os.makedirs(d, mode=0o700, exist_ok=True)
try:
    os.chmod(d, 0o700)
    parent = os.path.dirname(d)
    if os.path.basename(parent) == '.veron':
        os.chmod(parent, 0o700)
except Exception:
    pass
dest = os.path.join(d, base64.b64decode('{b64_file}').decode('utf-8', 'ignore'))
with open(dest, 'wb') as f:
    while True:
        chunk = sys.stdin.buffer.read(65536)
        if not chunk:
            break
        f.write(chunk)
try:
    os.chmod(dest, 0o600)
except Exception:
    pass
"#
    );
    let remote_cmd = crate::remote_exec::python_exec_command(&python_code);
    cmd.arg(remote_cmd);

    cmd.stdin(std::process::Stdio::piped());
    cmd.stdout(std::process::Stdio::null());
    cmd.stderr(std::process::Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn SSH process: {}", e))?;

    let bytes_to_write = bytes.to_vec();
    if let Some(mut stdin) = child.stdin.take() {
        std::thread::spawn(move || {
            use std::io::Write;
            let _ = stdin.write_all(&bytes_to_write);
            let _ = stdin.flush();
        });
    }

    let output = child
        .wait_with_output()
        .map_err(|e| format!("SSH wait error: {}", e))?;

    if !output.status.success() {
        let err_msg = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "Remote SSH upload failed (code {}): {}",
            output.status,
            err_msg.trim()
        ));
    }

    Ok(absolute_path)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteCapturesSyncResult {
    pub server_id: String,
    pub server_name: String,
    pub synced_count: usize,
    pub total_bytes: u64,
    pub skipped_count: usize,
    pub filenames: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteCapturesClearResult {
    pub server_id: String,
    pub server_name: String,
    pub deleted_count: usize,
    pub freed_bytes: u64,
}

pub fn sync_remote_captures_to_local(
    server: &crate::session::RemoteServer,
    captures_dir: &Path,
) -> Result<RemoteCapturesSyncResult, String> {
    let _ = std::fs::create_dir_all(captures_dir);

    let mut local_files = Vec::new();
    if let Ok(entries) = std::fs::read_dir(captures_dir) {
        for entry in entries.flatten() {
            if entry.path().is_file() {
                let name = entry.file_name().to_string_lossy().to_string();
                if !name.starts_with('.') {
                    local_files.push(name);
                }
            }
        }
    }
    let local_files_json = serde_json::to_string(&local_files).unwrap_or_else(|_| "[]".to_string());

    let cwd_escaped = server
        .default_cwd
        .as_deref()
        .map(|c| c.trim().trim_end_matches('/'))
        .filter(|c| !c.is_empty())
        .unwrap_or("");

    let python_code = format!(
        r#"import os, sys, json, zipfile, io, base64

def b64(x):
    return base64.b64decode(x).decode('utf-8', 'ignore')

try:
    existing = set(json.loads(sys.stdin.read()))
except Exception:
    existing = set()

candidates = []
custom_cwd = b64({cwd})
if custom_cwd:
    cand_custom = os.path.join(custom_cwd, '.veron', 'captures')
    if os.path.isdir(cand_custom):
        candidates.append(cand_custom)

home_captures = os.path.expanduser('~/.veron/captures')
if os.path.isdir(home_captures) and home_captures not in candidates:
    candidates.append(home_captures)

valid_exts = {{'.png', '.jpg', '.jpeg', '.webp', '.gif', '.svg', '.bmp'}}
to_pack = {{}}

for cdir in candidates:
    try:
        with os.scandir(cdir) as it:
            for e in it:
                if e.is_file() and not e.name.startswith('.'):
                    _, ext = os.path.splitext(e.name.lower())
                    if ext in valid_exts and e.name not in existing and e.name not in to_pack:
                        to_pack[e.name] = e.path
    except Exception:
        pass

if not to_pack:
    sys.exit(0)

buf = io.BytesIO()
with zipfile.ZipFile(buf, 'w', compression=zipfile.ZIP_DEFLATED) as zf:
    for fname, fpath in to_pack.items():
        try:
            zf.write(fpath, arcname=fname)
        except Exception:
            pass

sys.stdout.buffer.write(buf.getvalue())
"#,
        cwd = crate::remote_exec::b64_literal(cwd_escaped)
    );

    let output = crate::remote_exec::run_remote_python(
        server,
        &python_code,
        Some(local_files_json.as_bytes()),
    )?;

    if !output.status.success() {
        let err_msg = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "Remote captures sync failed (code {}): {}",
            output.status,
            err_msg.trim()
        ));
    }

    let bytes = output.stdout;
    if bytes.is_empty() || bytes.len() < 22 {
        return Ok(RemoteCapturesSyncResult {
            server_id: server.id.clone(),
            server_name: server.name.clone(),
            synced_count: 0,
            total_bytes: 0,
            skipped_count: local_files.len(),
            filenames: Vec::new(),
        });
    }

    let cursor = std::io::Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(cursor)
        .map_err(|e| format!("Failed to read zip archive from server: {}", e))?;

    let mut synced_count = 0;
    let mut total_bytes = 0u64;
    let mut synced_filenames = Vec::new();

    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .map_err(|e| format!("Corrupt zip entry: {}", e))?;

        let Ok(raw_name_cow) = file.name() else {
            continue;
        };
        let raw_name = raw_name_cow.to_string();
        let safe_name = sanitize_filename(&raw_name);

        if safe_name.is_empty()
            || safe_name.contains('/')
            || safe_name.contains('\\')
            || safe_name.contains("..")
        {
            continue;
        }

        if file.size() > 50 * 1024 * 1024 {
            continue;
        }

        let out_path = captures_dir.join(&safe_name);
        if out_path.exists() {
            continue;
        }

        let mut out_file = match std::fs::File::create(&out_path) {
            Ok(f) => f,
            Err(_) => continue,
        };

        if std::io::copy(&mut file, &mut out_file).is_ok() {
            synced_count += 1;
            total_bytes += file.size();
            synced_filenames.push(safe_name);
        }
    }

    Ok(RemoteCapturesSyncResult {
        server_id: server.id.clone(),
        server_name: server.name.clone(),
        synced_count,
        total_bytes,
        skipped_count: local_files.len(),
        filenames: synced_filenames,
    })
}

pub fn clear_remote_captures(
    server: &crate::session::RemoteServer,
    target_filename: Option<&str>,
) -> Result<RemoteCapturesClearResult, String> {
    let cwd_escaped = server
        .default_cwd
        .as_deref()
        .map(|c| c.trim().trim_end_matches('/'))
        .filter(|c| !c.is_empty())
        .unwrap_or("");

    let filename_escaped = match target_filename {
        Some(f) => sanitize_filename(f),
        None => String::new(),
    };

    let python_code = format!(
        r#"import os, sys, json, base64

def b64(x):
    return base64.b64decode(x).decode('utf-8', 'ignore')

candidates = []
custom_cwd = b64({cwd})
if custom_cwd:
    cand_custom = os.path.join(custom_cwd, '.veron', 'captures')
    if os.path.isdir(cand_custom):
        candidates.append(cand_custom)

home_captures = os.path.expanduser('~/.veron/captures')
if os.path.isdir(home_captures) and home_captures not in candidates:
    candidates.append(home_captures)

valid_exts = {{'.png', '.jpg', '.jpeg', '.webp', '.gif', '.svg', '.bmp'}}
target = b64({filename})

deleted_count = 0
freed_bytes = 0

for cdir in candidates:
    try:
        with os.scandir(cdir) as it:
            for e in it:
                if not e.is_file() or e.name.startswith('.'):
                    continue
                _, ext = os.path.splitext(e.name.lower())
                if ext in valid_exts:
                    if not target or e.name == target:
                        try:
                            sz = e.stat().st_size
                            os.remove(e.path)
                            deleted_count += 1
                            freed_bytes += sz
                        except Exception:
                            pass
    except Exception:
        pass

print(json.dumps({{"deleted_count": deleted_count, "freed_bytes": freed_bytes}}))
"#,
        cwd = crate::remote_exec::b64_literal(cwd_escaped),
        filename = crate::remote_exec::b64_literal(&filename_escaped)
    );

    let remote_cmd = crate::remote_exec::python_exec_command(&python_code);

    let mut cmd = crate::ssh::SshOptions::one_shot(8).base_command(server);
    cmd.arg(remote_cmd);

    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::piped());

    let output = cmd
        .output()
        .map_err(|e| format!("Failed to spawn SSH process: {}", e))?;

    if !output.status.success() {
        let err_msg = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "Remote captures cleanup failed (code {}): {}",
            output.status,
            err_msg.trim()
        ));
    }

    let out_str = String::from_utf8_lossy(&output.stdout);
    let trimmed = out_str.trim();

    #[derive(Deserialize)]
    struct PyClearResult {
        deleted_count: usize,
        freed_bytes: u64,
    }

    let json_line = trimmed
        .lines()
        .rev()
        .find(|l| l.trim().starts_with('{') && l.trim().ends_with('}'))
        .unwrap_or(trimmed);

    let parsed: PyClearResult = serde_json::from_str(json_line).unwrap_or(PyClearResult {
        deleted_count: 0,
        freed_bytes: 0,
    });

    Ok(RemoteCapturesClearResult {
        server_id: server.id.clone(),
        server_name: server.name.clone(),
        deleted_count: parsed.deleted_count,
        freed_bytes: parsed.freed_bytes,
    })
}

/// Prunes expired screenshots on a remote SSH server (older than `older_than_hours`),
/// scanning both `<default_cwd>/.veron/captures` and `~/.veron/captures` for the
/// logged-in remote user, and tightening directory permissions to `0700`.
pub fn prune_remote_captures(
    server: &crate::session::RemoteServer,
    older_than_hours: u64,
) -> Result<RemoteCapturesClearResult, String> {
    if older_than_hours == 0 {
        return Ok(RemoteCapturesClearResult {
            server_id: server.id.clone(),
            server_name: server.name.clone(),
            deleted_count: 0,
            freed_bytes: 0,
        });
    }

    let cwd_escaped = server
        .default_cwd
        .as_deref()
        .map(|c| c.trim().trim_end_matches('/'))
        .filter(|c| !c.is_empty())
        .unwrap_or("");
    let cutoff_secs = older_than_hours.saturating_mul(3600);

    let python_code = format!(
        r#"import os, time, json, base64

def b64(x):
    return base64.b64decode(x).decode('utf-8', 'ignore')

candidates = []
custom_cwd = b64({cwd})
if custom_cwd:
    cand_custom = os.path.join(custom_cwd, '.veron', 'captures')
    if os.path.isdir(cand_custom):
        candidates.append(cand_custom)

home_captures = os.path.expanduser('~/.veron/captures')
if os.path.isdir(home_captures) and home_captures not in candidates:
    candidates.append(home_captures)

valid_exts = {{'.png', '.jpg', '.jpeg', '.webp', '.gif', '.svg', '.bmp'}}
now = time.time()
cutoff = {cutoff}
deleted_count = 0
freed_bytes = 0

for cdir in candidates:
    try:
        os.chmod(cdir, 0o700)
        parent = os.path.dirname(cdir)
        if os.path.basename(parent) == '.veron':
            os.chmod(parent, 0o700)
    except Exception:
        pass
    try:
        with os.scandir(cdir) as it:
            for e in it:
                if not e.is_file() or e.name.startswith('.'):
                    continue
                _, ext = os.path.splitext(e.name.lower())
                if ext not in valid_exts:
                    continue
                try:
                    st = e.stat()
                    if now - st.st_mtime >= cutoff:
                        os.remove(e.path)
                        deleted_count += 1
                        freed_bytes += st.st_size
                except Exception:
                    pass
    except Exception:
        pass

print(json.dumps({{"deleted_count": deleted_count, "freed_bytes": freed_bytes}}))
"#,
        cwd = crate::remote_exec::b64_literal(cwd_escaped),
        cutoff = cutoff_secs
    );

    let remote_cmd = crate::remote_exec::python_exec_command(&python_code);
    let mut cmd = crate::ssh::SshOptions::one_shot(6).base_command(server);
    cmd.arg(remote_cmd);
    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::piped());

    let output = cmd
        .output()
        .map_err(|e| format!("Failed to spawn SSH prune process: {}", e))?;

    if !output.status.success() {
        let err_msg = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "Remote captures prune failed (code {}): {}",
            output.status,
            err_msg.trim()
        ));
    }

    let out_str = String::from_utf8_lossy(&output.stdout);
    let trimmed = out_str.trim();

    #[derive(Deserialize)]
    struct PyPruneResult {
        deleted_count: usize,
        freed_bytes: u64,
    }

    let json_line = trimmed
        .lines()
        .rev()
        .find(|l| l.trim().starts_with('{') && l.trim().ends_with('}'))
        .unwrap_or(trimmed);

    let parsed: PyPruneResult = serde_json::from_str(json_line).unwrap_or(PyPruneResult {
        deleted_count: 0,
        freed_bytes: 0,
    });

    Ok(RemoteCapturesClearResult {
        server_id: server.id.clone(),
        server_name: server.name.clone(),
        deleted_count: parsed.deleted_count,
        freed_bytes: parsed.freed_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_image_extension() {
        assert_eq!(detect_image_extension("", b"\x89PNG\r\n\x1a\n..."), "png");
        assert_eq!(detect_image_extension("", b"\xff\xd8\xff\xe0..."), "jpg");
        assert_eq!(detect_image_extension("", b"GIF89a..."), "gif");
        assert_eq!(
            detect_image_extension("", b"RIFF\x00\x00\x00\x00WEBP..."),
            "webp"
        );
        assert_eq!(detect_image_extension("", b"BM..."), "bmp");
        assert_eq!(
            detect_image_extension("", b"<svg viewBox=\"0 0 100 100\"></svg>"),
            "svg"
        );
        assert_eq!(
            detect_image_extension("data:image/webp;base64", b"unknown bytes"),
            "webp"
        );
    }

    #[test]
    fn test_sanitize_filename() {
        assert_eq!(
            sanitize_filename("my architecture (v2).png"),
            "my_architecture__v2_.png"
        );
        assert_eq!(sanitize_filename("../../../danger.png"), "danger.png");
        assert_eq!(sanitize_filename("___"), "image");
    }

    #[test]
    fn test_format_capture_path() {
        assert_eq!(
            format_capture_path("C:/dev/shot.png", "./shot.png", Some("absolute")),
            "C:/dev/shot.png"
        );
        assert_eq!(
            format_capture_path("C:/dev/shot.png", "./shot.png", Some("relative")),
            "./shot.png"
        );
        assert_eq!(
            format_capture_path("C:/dev/shot.png", "./shot.png", Some("markdown")),
            "![screenshot](file:///C:/dev/shot.png)"
        );
        assert_eq!(
            format_capture_path(
                "/root/.veron/captures/shot.webp",
                "./shot.webp",
                Some("markdown")
            ),
            "![screenshot](file:///root/.veron/captures/shot.webp)"
        );
        assert_eq!(
            format_capture_path("C:/My Dev/shot.png", "sub dir/shot.png", Some("absolute")),
            "\"C:/My Dev/shot.png\""
        );
        assert_eq!(
            format_capture_path("C:/My Dev/shot.png", "sub dir/shot.png", Some("relative")),
            "\"sub dir/shot.png\""
        );
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn test_relative_path_nested() {
        let base = Path::new(r"C:\Users\example\Documents\dev\veron");
        let target = Path::new(
            r"C:\Users\example\Documents\dev\veron\.veron\captures\screenshot_20260910_070000.png",
        );
        let rel = calculate_relative_path(base, target);
        assert_eq!(rel, ".veron/captures/screenshot_20260910_070000.png");
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn test_relative_path_subdirectory() {
        let base = Path::new(r"C:\Users\example\Documents\dev\veron\src-tauri");
        let target = Path::new(
            r"C:\Users\example\Documents\dev\veron\.veron\captures\screenshot_20260910_070000.png",
        );
        let rel = calculate_relative_path(base, target);
        assert_eq!(rel, "../.veron/captures/screenshot_20260910_070000.png");
    }

    #[test]
    fn test_relative_path_unix() {
        let base = Path::new("/home/example/dev/veron");
        let target = Path::new("/home/example/dev/veron/.veron/captures/screenshot.png");
        let rel = calculate_relative_path(base, target);
        assert_eq!(rel, ".veron/captures/screenshot.png");

        let base_sub = Path::new("/home/example/dev/veron/src-tauri");
        let rel_sub = calculate_relative_path(base_sub, target);
        assert_eq!(rel_sub, "../.veron/captures/screenshot.png");
    }

    #[test]
    fn test_saved_capture_serialization() {
        let cap_local = SavedCapture {
            file_path: "C:/dev/shot.webp".to_string(),
            relative_path: "./shot.webp".to_string(),
            remote_path: None,
        };
        let json_local = serde_json::to_string(&cap_local).unwrap();
        assert!(!json_local.contains("remote_path"));

        let cap_remote = SavedCapture {
            file_path: "C:/dev/shot.webp".to_string(),
            relative_path: "./shot.webp".to_string(),
            remote_path: Some("/home/example/.veron/captures/shot.webp".to_string()),
        };
        let json_remote = serde_json::to_string(&cap_remote).unwrap();
        assert!(json_remote.contains("/home/example/.veron/captures/shot.webp"));
    }

    #[test]
    fn test_remote_captures_sync_result_serialization() {
        let res = RemoteCapturesSyncResult {
            server_id: "srv-123".to_string(),
            server_name: "Production VPS".to_string(),
            synced_count: 3,
            total_bytes: 102400,
            skipped_count: 5,
            filenames: vec!["screenshot_18102026_001.webp".to_string()],
        };
        let json = serde_json::to_string(&res).unwrap();
        assert!(json.contains("srv-123"));
        assert!(json.contains("Production VPS"));
        assert!(json.contains("screenshot_18102026_001.webp"));
    }

    #[test]
    fn test_remote_captures_clear_result_serialization() {
        let res = RemoteCapturesClearResult {
            server_id: "srv-456".to_string(),
            server_name: "Staging VPS".to_string(),
            deleted_count: 7,
            freed_bytes: 204800,
        };
        let json = serde_json::to_string(&res).unwrap();
        assert!(json.contains("srv-456"));
        assert!(json.contains("Staging VPS"));
        assert!(json.contains("\"deleted_count\":7"));
        assert!(json.contains("\"freed_bytes\":204800"));
    }
}
