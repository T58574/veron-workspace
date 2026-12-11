//! Local filesystem confinement for the `/api/fs/*` endpoints.
//!
//! The session token is a bearer secret: whoever holds it can drive the
//! terminal. The file panel must therefore not turn into a "read the whole
//! disk" primitive for anyone who only ever saw a token from a URL, a QR
//! code or a screenshot.
//!
//! Remote (SSH) browsing is unaffected — this module only governs the
//! *local* fallback branch of the handlers.

use std::path::PathBuf;

use axum::http::StatusCode;

use crate::server::handlers::files_ssh::get_default_linux_home;
use crate::session::SessionManager;

/// Directories the local filesystem API may serve: the user's home plus every
/// configured workspace root. Everything else (system paths, other users'
/// homes) is out of reach.
pub fn local_fs_allowed_roots(manager: &SessionManager) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();

    let mut add_root = |candidate: PathBuf| {
        if let Ok(canon) = candidate.canonicalize() {
            if !roots.contains(&canon) {
                roots.push(canon);
            }
        }
    };

    add_root(get_default_linux_home());
    for workspace in manager.list_workspaces() {
        let trimmed = workspace.path.trim();
        if !trimmed.is_empty()
            && !crate::fs_policy::is_filesystem_root(trimmed)
            && !crate::fs_policy::is_protected_path(trimmed, crate::fs_policy::FsScope::Local)
        {
            add_root(PathBuf::from(trimmed));
        }
    }

    roots
}

/// Resolve a caller-supplied local path and refuse anything that escapes the
/// allowed roots.
///
/// `canonicalize` is deliberate: it resolves symlinks *before* the check, so
/// a symlink planted inside the home directory cannot point at `/etc`.
pub fn resolve_local_fs_path(
    path_str: Option<&str>,
    allowed_roots: &[PathBuf],
) -> Result<PathBuf, StatusCode> {
    if allowed_roots.is_empty() {
        return Err(StatusCode::FORBIDDEN);
    }

    let candidate = match path_str {
        Some(raw) if !raw.trim().is_empty() => PathBuf::from(raw.trim().replace('\\', "/")),
        // No path given: serve the first allowed root (the home directory).
        _ => allowed_roots[0].clone(),
    };

    let canon = candidate
        .canonicalize()
        .map_err(|_| StatusCode::NOT_FOUND)?;

    if !allowed_roots.iter().any(|root| canon.starts_with(root)) {
        return Err(StatusCode::FORBIDDEN);
    }

    Ok(canon)
}
