use super::files::{FileEntry, UploadFileResult};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path as StdPath, PathBuf};

use crate::fs_policy::{self, FsScope};
use crate::remote_exec::{b64_literal, python_exec_command};
use crate::server::handlers::files_archive::{
    MAX_ARCHIVE_ENTRIES, MAX_ARCHIVE_UNCOMPRESSED_BYTES, MAX_EXTRACT_ENTRIES,
    MAX_EXTRACT_UNCOMPRESSED_BYTES,
};

pub fn get_default_linux_home() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        let p = PathBuf::from(home);
        if p.exists() {
            return p;
        }
    }
    if let Ok(userprofile) = std::env::var("USERPROFILE") {
        let p = PathBuf::from(userprofile);
        if p.exists() {
            return p;
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn create_ssh_process_command(server: &crate::session::RemoteServer) -> std::process::Command {
    crate::ssh::SshOptions::transfer(10).base_command(server)
}

/// Runs a Python script on the remote host and returns the raw output.
///
/// The script travels base64 encoded, and the values inside it travel as
/// base64 data: a path can never become code on the far side.
fn run_remote_script(
    server: &crate::session::RemoteServer,
    script: &str,
) -> Result<std::process::Output, String> {
    let mut cmd = create_ssh_process_command(server);
    cmd.arg(python_exec_command(script));
    cmd.output()
        .map_err(|e| format!("Failed to run ssh: {}", e))
}

#[derive(Serialize, Deserialize)]
pub struct ServerFsListResponse {
    pub current_path: String,
    pub parent_path: Option<String>,
    pub entries: Vec<FileEntry>,
}

pub fn run_ssh_list_files(
    server: &crate::session::RemoteServer,
    target_path: &str,
) -> Result<ServerFsListResponse, String> {
    let b64_target = b64_literal(target_path);

    let python_code = format!(
        r#"import os, sys, json, base64
raw_target = base64.b64decode({b64_target}).decode('utf-8', 'ignore').strip()
p = os.path.abspath(raw_target) if raw_target else os.path.expanduser('~')
try:
    entries = []
    with os.scandir(p) as it:
        for e in it:
            if e.name.startswith('.') and e.name != '.veron':
                continue
            try:
                st = e.stat()
                entries.append({{
                    'name': e.name,
                    'is_dir': e.is_dir(),
                    'size': st.st_size if not e.is_dir() else 0,
                    'modified_ms': int(st.st_mtime * 1000)
                }})
            except Exception:
                pass
    entries.sort(key=lambda x: (not x['is_dir'], x['name'].lower()))
    parent = os.path.dirname(p)
    if parent == p:
        parent = None
    print(json.dumps({{'current_path': p, 'parent_path': parent, 'entries': entries}}))
except Exception as ex:
    print(json.dumps({{'error': str(ex)}}))
    sys.exit(1)
"#
    );

    let output = run_remote_script(server, &python_code)?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    if !output.status.success() {
        let err_msg = if let Some(err_line) = stdout
            .lines()
            .map(|l| l.trim())
            .find(|l| l.starts_with("{\"error\":"))
        {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(err_line) {
                v.get("error")
                    .and_then(|s| s.as_str())
                    .unwrap_or(err_line)
                    .to_string()
            } else {
                err_line.to_string()
            }
        } else if !stderr.trim().is_empty() {
            stderr.trim().to_string()
        } else if !stdout.trim().is_empty() {
            stdout.trim().to_string()
        } else {
            format!("SSH command exited with status {}", output.status)
        };
        return Err(format!("SSH error: {}", err_msg));
    }

    let json_line = stdout
        .lines()
        .map(|l| l.trim())
        .find(|l| l.starts_with("{\"current_path\":"))
        .unwrap_or_else(|| stdout.trim());

    let res: ServerFsListResponse = serde_json::from_str(json_line).map_err(|e| {
        format!(
            "Invalid JSON from remote SSH: {} (output: {})",
            e,
            stdout.trim()
        )
    })?;
    Ok(res)
}

pub fn run_ssh_mkdir(
    server: &crate::session::RemoteServer,
    parent_path: &str,
    dir_name: &str,
) -> Result<(), String> {
    let clean_name = dir_name.trim();
    if !fs_policy::is_valid_entry_name(clean_name) {
        return Err("Invalid folder name".into());
    }
    let target = format!("{}/{}", parent_path.trim_end_matches('/'), clean_name);

    let b64_target = b64_literal(&target);
    let python_code = format!(
        r#"import os, sys, base64
t = base64.b64decode({b64_target}).decode('utf-8', 'ignore')
try:
    os.makedirs(t, exist_ok=True)
except Exception as ex:
    sys.stderr.write(str(ex))
    sys.exit(1)
"#
    );

    let output = run_remote_script(server, &python_code)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if !stderr.is_empty() {
            stderr
        } else {
            "Failed to create folder on remote server".to_string()
        });
    }
    Ok(())
}

pub fn run_ssh_delete(
    server: &crate::session::RemoteServer,
    target_path: &str,
) -> Result<(), String> {
    let clean = target_path.trim();
    // The policy decides, not a list written next to the script: the same
    // module guards the local fallback.
    if clean.is_empty() || fs_policy::is_protected_path(clean, FsScope::Remote) {
        return Err("Cannot delete protected path".into());
    }

    // The remote side keeps the same list as a net. It travels as data, not
    // as a hand-written copy of the rule.
    let protected =
        serde_json::to_string(fs_policy::remote_protected_paths()).unwrap_or_else(|_| "[]".into());
    let b64_protected = b64_literal(&protected);
    let b64_target = b64_literal(clean);
    let python_code = format!(
        r#"import os, sys, shutil, base64, json
t = base64.b64decode({b64_target}).decode('utf-8', 'ignore').strip()
protected = json.loads(base64.b64decode({b64_protected}).decode('utf-8', 'ignore'))
key = t.rstrip('/').lower() or '/'
if key in protected:
    sys.stderr.write('Cannot delete protected system directory')
    sys.exit(1)
try:
    if os.path.isdir(t):
        shutil.rmtree(t)
    elif os.path.exists(t):
        os.remove(t)
    else:
        sys.stderr.write('Item does not exist: ' + t)
        sys.exit(1)
except Exception as ex:
    sys.stderr.write(str(ex))
    sys.exit(1)
"#
    );

    let output = run_remote_script(server, &python_code)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if !stderr.is_empty() {
            stderr
        } else {
            "Failed to delete item on remote server".to_string()
        });
    }
    Ok(())
}

pub fn run_ssh_upload(
    server: &crate::session::RemoteServer,
    target_dir: &str,
    filename: &str,
    file_path: &StdPath,
    auto_extract: bool,
) -> Result<UploadFileResult, String> {
    let is_zip = filename.to_lowercase().ends_with(".zip");
    let clean_file = StdPath::new(filename)
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_else(|| "upload.bin".to_string());

    let b64_target_dir = b64_literal(target_dir);
    let b64_clean_file = b64_literal(&clean_file);
    let max_extract_entries = MAX_EXTRACT_ENTRIES;
    let max_extract_bytes = MAX_EXTRACT_UNCOMPRESSED_BYTES;

    let python_code = if is_zip && auto_extract {
        format!(
            r#"import sys, os, zipfile, tempfile, base64
dest = base64.b64decode({b64_target_dir}).decode('utf-8', 'ignore')
max_entries = {max_extract_entries}
max_bytes = {max_extract_bytes}
try:
    os.makedirs(dest, exist_ok=True)
    with tempfile.NamedTemporaryFile(delete=False, suffix='.zip') as tmp:
        tmp_name = tmp.name
        while True:
            chunk = sys.stdin.buffer.read(65536)
            if not chunk:
                break
            tmp.write(chunk)

    count = 0
    dest_abs = os.path.abspath(dest)
    try:
        with zipfile.ZipFile(tmp_name, 'r') as z:
            members = z.infolist()
            if len(members) > max_entries:
                sys.stderr.write('Archive contains too many entries (max %d)' % max_entries)
                sys.exit(1)
            total = 0
            for member in members:
                if member.is_dir():
                    target_path = os.path.abspath(os.path.join(dest, member.filename))
                    if os.path.commonpath([dest_abs, target_path]) == dest_abs:
                        os.makedirs(target_path, exist_ok=True)
                    continue
                target_path = os.path.abspath(os.path.join(dest, member.filename))
                if os.path.commonpath([dest_abs, target_path]) != dest_abs:
                    continue
                parent_dir = os.path.dirname(target_path)
                os.makedirs(parent_dir, exist_ok=True)
                if os.path.islink(target_path):
                    continue
                with z.open(member, 'r') as src, open(target_path, 'wb') as dst:
                    while True:
                        buf = src.read(65536)
                        if not buf:
                            break
                        total += len(buf)
                        if total > max_bytes:
                            dst.close()
                            if os.path.exists(target_path):
                                os.remove(target_path)
                            sys.stderr.write('Archive exceeds maximum uncompressed size limit')
                            sys.exit(1)
                        dst.write(buf)
                count += 1
        print(count)
    finally:
        if os.path.exists(tmp_name):
            os.remove(tmp_name)
except Exception as ex:
    sys.stderr.write(str(ex))
    sys.exit(1)
"#
        )
    } else {
        format!(
            r#"import sys, os, base64
dest_dir = base64.b64decode({b64_target_dir}).decode('utf-8', 'ignore')
fname = base64.b64decode({b64_clean_file}).decode('utf-8', 'ignore')
try:
    os.makedirs(dest_dir, exist_ok=True)
    dest_path = os.path.join(dest_dir, fname)
    with open(dest_path, 'wb') as f:
        while True:
            chunk = sys.stdin.buffer.read(65536)
            if not chunk:
                break
            f.write(chunk)
    print(1)
except Exception as ex:
    sys.stderr.write(str(ex))
    sys.exit(1)
"#
        )
    };

    let mut cmd = create_ssh_process_command(server);
    cmd.arg(python_exec_command(&python_code));
    cmd.stdin(std::process::Stdio::piped());
    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn ssh: {}", e))?;
    if let Some(mut stdin) = child.stdin.take() {
        let mut file =
            File::open(file_path).map_err(|e| format!("Failed to open temp upload file: {}", e))?;
        let mut buffer = [0u8; 65536];
        loop {
            let n = file
                .read(&mut buffer)
                .map_err(|e| format!("Failed to read temp upload file: {}", e))?;
            if n == 0 {
                break;
            }
            stdin
                .write_all(&buffer[..n])
                .map_err(|e| format!("Failed to write upload data to ssh: {}", e))?;
        }
        let _ = stdin.flush();
        drop(stdin);
    }

    let output = child
        .wait_with_output()
        .map_err(|e| format!("Failed to wait for ssh: {}", e))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if !stderr.is_empty() {
            stderr
        } else {
            "Failed to upload file to remote server".to_string()
        });
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let last_line = stdout
        .lines()
        .map(|l| l.trim())
        .rfind(|l| !l.is_empty())
        .unwrap_or("1");
    let extracted_count = last_line.parse::<usize>().unwrap_or(1);

    Ok(UploadFileResult {
        success: true,
        filename: filename.to_string(),
        extracted: is_zip && auto_extract,
        file_count: extracted_count,
        message: format!("Uploaded to {}", target_dir),
    })
}

pub fn run_ssh_download_to_temp_file(
    server: &crate::session::RemoteServer,
    target_path: &str,
) -> Result<(String, PathBuf), String> {
    let b64_path = b64_literal(target_path);
    let excluded =
        serde_json::to_string(fs_policy::excluded_dir_names()).unwrap_or_else(|_| "[]".into());
    let b64_excluded = b64_literal(&excluded);
    let max_entries = MAX_ARCHIVE_ENTRIES;
    let max_bytes = MAX_ARCHIVE_UNCOMPRESSED_BYTES;
    let python_code = format!(
        r#"import sys, os, zipfile, base64, json
p = base64.b64decode({b64_path}).decode('utf-8', 'ignore')
excluded = json.loads(base64.b64decode({b64_excluded}).decode('utf-8', 'ignore'))
max_entries = {max_entries}
max_bytes = {max_bytes}
if not os.path.exists(p):
    sys.stderr.write('Path does not exist: ' + p)
    sys.exit(1)
if os.path.isfile(p):
    print('__VERON_FILE__:' + os.path.basename(p))
    sys.stdout.flush()
    with open(p, 'rb') as f:
        while True:
            chunk = f.read(65536)
            if not chunk:
                break
            sys.stdout.buffer.write(chunk)
            sys.stdout.buffer.flush()
else:
    print('__VERON_DIR__:' + os.path.basename(p.rstrip('/')) + '.zip')
    sys.stdout.flush()
    z = zipfile.ZipFile(sys.stdout.buffer, 'w', zipfile.ZIP_DEFLATED)
    count = 0
    total = 0
    for root, dirs, files in os.walk(p):
        dirs[:] = [d for d in dirs if d not in excluded]
        for f in files:
            fp = os.path.join(root, f)
            rp = os.path.relpath(fp, p)
            count += 1
            if count > max_entries:
                sys.stderr.write('Archive contains too many files (max %d)' % max_entries)
                sys.exit(1)
            total += os.path.getsize(fp)
            if total > max_bytes:
                sys.stderr.write('Archive exceeds uncompressed size limit')
                sys.exit(1)
            z.write(fp, rp)
    z.close()
"#
    );

    let mut cmd = create_ssh_process_command(server);
    cmd.arg(python_exec_command(&python_code));
    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to run ssh: {}", e))?;
    let stdout = child.stdout.take().ok_or("Failed to open SSH stdout")?;
    let mut reader = BufReader::new(stdout);

    let mut header_line = String::new();
    reader
        .read_line(&mut header_line)
        .map_err(|e| format!("Failed to read SSH header: {}", e))?;

    let filename = if header_line.starts_with("__VERON_FILE__:") {
        header_line
            .trim_start_matches("__VERON_FILE__:")
            .trim()
            .to_string()
    } else if header_line.starts_with("__VERON_DIR__:") {
        header_line
            .trim_start_matches("__VERON_DIR__:")
            .trim()
            .to_string()
    } else {
        let stderr_out = child
            .wait_with_output()
            .map(|o| String::from_utf8_lossy(&o.stderr).trim().to_string())
            .unwrap_or_default();
        return Err(if !stderr_out.is_empty() {
            format!("SSH error: {}", stderr_out)
        } else if !header_line.trim().is_empty() {
            format!("Unexpected remote output: {}", header_line.trim())
        } else {
            "Failed to download item from remote server".to_string()
        });
    };

    let temp_path = std::env::temp_dir().join(format!("veron_dl_{}.tmp", uuid::Uuid::new_v4()));
    let mut temp_file = std::fs::File::create(&temp_path)
        .map_err(|e| format!("Failed to create temp download file: {}", e))?;

    let mut chunk = [0u8; 64 * 1024];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                temp_file.write_all(&chunk[..n]).map_err(|e| {
                    let _ = std::fs::remove_file(&temp_path);
                    format!("Failed writing download chunk: {}", e)
                })?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                let _ = std::fs::remove_file(&temp_path);
                return Err(format!("Download stream read error: {}", e));
            }
        }
    }
    temp_file
        .flush()
        .map_err(|e| format!("Failed to flush temp file: {}", e))?;

    let output = child
        .wait_with_output()
        .map_err(|e| format!("SSH wait error: {}", e))?;
    if !output.status.success() {
        let _ = std::fs::remove_file(&temp_path);
        // The remote side explains itself on stderr: without it the user
        // sees only the exit code of a stream that broke halfway.
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if !stderr.is_empty() {
            format!("SSH error: {}", stderr)
        } else {
            format!("SSH command exited with status {}", output.status)
        });
    }

    Ok((filename, temp_path))
}
