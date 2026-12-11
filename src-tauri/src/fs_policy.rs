//! The rules of the filesystem: what may be named, and what may be deleted.
//!
//! The rules used to live in three places — the `/api/fs/*` handlers, the
//! workspace file handlers and the SSH handlers — and they had drifted. The
//! name validation differed, the protected path lists differed, and the local
//! guard matched raw prefixes, so `/etcetera` was protected as if it were
//! `/etc`.
//!
//! One module owns the rules now. The scope keeps the two threat models
//! apart on purpose:
//!
//! * [`FsScope::Local`] — the local fallback of the API. Whoever holds the
//!   session token can drive the terminal, so the file panel must not become
//!   a "read the whole disk" primitive. The system directories are protected.
//! * [`FsScope::Remote`] — a host the user already owns and reaches over SSH
//!   with a shell. Only the roots are protected; their home directory is
//!   theirs to delete.
//!
//! Two kinds of protection live side by side, and the difference matters:
//!
//! * a **root** is protected as itself — `/home` is off limits, but the files
//!   below it belong to the user. The home directory is the working area of
//!   the file panel; a subtree rule there would lock the user's own files
//!   away and break the panel completely.
//! * a **tree** is protected with everything below it — `/etc` covers
//!   `/etc/ssh` as well.

/// Which rules apply to a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsScope {
    /// The local fallback of the API: reachable with the session token alone.
    Local,
    /// A remote host over SSH: the owner already has a shell there.
    Remote,
}

/// The paths the local scope protects as themselves.
///
/// Nothing below them is protected: the home directory holds the user's
/// work, and `/tmp` and `/var` are common workspace roots.
const LOCAL_PROTECTED_ROOTS: &[&str] = &["/", "/home", "/root", "/var", "/opt", "/tmp", "c:/users"];

/// The trees the local scope protects: the directory and everything below it.
const LOCAL_PROTECTED_TREES: &[&str] = &[
    "/etc",
    "/usr",
    "/bin",
    "/sbin",
    "/boot",
    "/dev",
    "/sys",
    "/proc",
    "c:/windows",
    "c:/program files",
    "c:/program files (x86)",
    "c:/programdata",
];

/// The paths a remote host may never delete.
///
/// The remote side is a host the owner reaches with a shell anyway, so only
/// the roots are protected — their home directory is theirs to delete.
const REMOTE_PROTECTED: &[&str] = &["/", "/home", "/root", "/etc"];

/// Normalise a path for the comparison: forward slashes, strip Windows
/// extended-length `\\?\` prefix, collapse duplicate slashes, no trailing
/// slash, lower case.
fn normalize(path: &str) -> String {
    let mut normalized = path.trim().replace('\\', "/").to_lowercase();
    if let Some(stripped) = normalized.strip_prefix("//?/") {
        normalized = stripped.to_string();
    } else if let Some(stripped) = normalized.strip_prefix("//./") {
        normalized = stripped.to_string();
    }
    while normalized.contains("//") {
        normalized = normalized.replace("//", "/");
    }
    while normalized.len() > 1 && normalized.ends_with('/') {
        normalized.pop();
    }
    normalized
}

/// Returns true if `path` refers to a filesystem root such as `/` or `C:\`.
pub fn is_filesystem_root(path: &str) -> bool {
    let n = normalize(path);
    if n == "/" {
        return true;
    }
    let bytes = n.as_bytes();
    (bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
        || (bytes.len() == 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'/')
}

/// Does `path` sit under `tree`, component by component?
///
/// `starts_with` on the raw string is not enough: it protects `/etcetera` when
/// it means to protect `/etc`.
fn is_under(path: &str, tree: &str) -> bool {
    if tree == "/" {
        return path == "/";
    }
    path == tree || path.starts_with(&format!("{}/", tree))
}

/// Is this a valid name for a new folder or file?
///
/// The name must not carry a path of its own: no separator, no `..` and no
/// colon (which is illegal in a Windows name and reserved on the remote
/// side).
pub fn is_valid_entry_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && trimmed != "."
        && trimmed != ".."
        && !trimmed.contains('/')
        && !trimmed.contains('\\')
        && !trimmed.contains("..")
        && !trimmed.contains(':')
        && !trimmed.contains('\0')
}

/// May this path be deleted?
///
/// The scope decides which list applies. The home directory of the local user
/// is protected by the caller, because it depends on the environment.
pub fn is_protected_path(path: &str, scope: FsScope) -> bool {
    let normalized = normalize(path);
    match scope {
        FsScope::Local => {
            LOCAL_PROTECTED_ROOTS.iter().any(|root| normalized == *root)
                || LOCAL_PROTECTED_TREES
                    .iter()
                    .any(|tree| is_under(&normalized, tree))
        }
        FsScope::Remote => REMOTE_PROTECTED.iter().any(|exact| normalized == *exact),
    }
}

/// The protected paths of the remote scope, as data.
///
/// The remote script receives the list instead of a hand-written copy, so the
/// two cannot drift.
pub fn remote_protected_paths() -> &'static [&'static str] {
    REMOTE_PROTECTED
}

/// The directories an archive leaves out: the heavy build output of a project.
///
/// The same list rules both sides of the seam, so a directory packed on the
/// host and a directory packed locally hold the same files. The names are
/// matched per path component: a project called `mytarget` is not a `target`.
pub fn excluded_dir_names() -> &'static [&'static str] {
    &["node_modules", "target", ".git", ".next", "__pycache__"]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_may_not_carry_a_path() {
        assert!(is_valid_entry_name("docs"));
        assert!(is_valid_entry_name("  spaced  "));
        assert!(!is_valid_entry_name(""));
        assert!(!is_valid_entry_name("   "));
        assert!(!is_valid_entry_name("a/b"));
        assert!(!is_valid_entry_name("a\\b"));
        assert!(!is_valid_entry_name(".."));
        assert!(!is_valid_entry_name("../etc"));
        assert!(!is_valid_entry_name("c:name"));
    }

    #[test]
    fn the_local_scope_protects_the_system_directories() {
        for path in [
            "/",
            "/etc",
            "/etc/ssh",
            "/usr/bin",
            "/var",
            "c:/windows/system32",
        ] {
            assert!(
                is_protected_path(path, FsScope::Local),
                "{} must be protected",
                path
            );
        }
    }

    #[test]
    fn the_local_scope_protects_the_system_trees() {
        for path in [
            "/etc/ssh/sshd_config",
            "/usr/local/lib/node",
            "/bin/ls",
            "/proc/1/status",
            "c:/windows/system32/cmd.exe",
        ] {
            assert!(
                is_protected_path(path, FsScope::Local),
                "{} must be protected",
                path
            );
        }
    }

    #[test]
    fn the_local_scope_matches_per_component() {
        // `/etcetera` is not `/etc`: a raw prefix match protected it by
        // accident.
        assert!(!is_protected_path("/etcetera", FsScope::Local));
        assert!(!is_protected_path("/homebrew", FsScope::Local));
        assert!(!is_protected_path("/projects/veron", FsScope::Local));
    }

    #[test]
    fn the_local_scope_leaves_the_working_area_alone() {
        // The file panel lives in the home directory: the rules must not lock
        // the user's own files away.
        assert!(!is_protected_path("/home/veron", FsScope::Local));
        assert!(!is_protected_path("/home/example/notes.md", FsScope::Local));
        assert!(!is_protected_path(
            "/tmp/veron-build/out.txt",
            FsScope::Local
        ));
        assert!(!is_protected_path("/var/log/veron.log", FsScope::Local));
    }

    #[test]
    fn the_remote_scope_protects_only_the_roots() {
        assert!(is_protected_path("/", FsScope::Remote));
        assert!(is_protected_path("/home", FsScope::Remote));
        assert!(is_protected_path("/root", FsScope::Remote));
        assert!(is_protected_path("/etc", FsScope::Remote));
        // The home directory of the owner is theirs to delete.
        assert!(!is_protected_path("/home/veron", FsScope::Remote));
        assert!(!is_protected_path("/var/log", FsScope::Remote));
    }

    #[test]
    fn the_trailing_separator_does_not_change_the_verdict() {
        assert!(is_protected_path("/etc/", FsScope::Local));
        assert!(!is_protected_path("/etcetera/", FsScope::Local));
        assert!(is_protected_path("/etc/", FsScope::Remote));
    }

    #[test]
    fn the_remote_guard_and_the_remote_list_agree() {
        // The list travels to the remote script as data: if it drifts away
        // from the guard, the two nets stop covering the same paths.
        for path in remote_protected_paths() {
            assert!(
                is_protected_path(path, FsScope::Remote),
                "{} must be protected on both sides",
                path
            );
        }
    }

    #[test]
    fn the_excluded_directories_are_the_build_output() {
        let excluded = excluded_dir_names();
        assert!(excluded.contains(&"node_modules"));
        assert!(excluded.contains(&"target"));
        assert!(excluded.contains(&".git"));
        // The list is matched per component: `mytarget` is not a `target`.
        assert!(!excluded.contains(&"mytarget"));
    }
}
