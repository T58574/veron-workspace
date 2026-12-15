pub mod ansi;
pub mod capture_retention;
pub mod captures;
pub mod configs;
pub mod manager;
pub mod output;
pub mod paths;
pub mod servers;
pub mod settings;
pub mod snapshot;
pub mod storage;
pub mod types;
pub mod workspaces;

#[cfg(test)]
mod tests;

pub use manager::SessionManager;
pub use output::OutputChunk;
pub use servers::{ensure_veron_ssh_key, normalize_ssh_path};
pub use types::{
    ActiveState, CaptureStats, NamedConfig, RemoteServer, Session, SessionInfo, VeronSettings,
    Workspace,
};

/// Size of the per-session scrollback buffer.
pub const MAX_HISTORY_BYTES: usize = 512 * 1024;

// Re-export captures utilities for compatibility with existing imports
pub use crate::captures::{format_capture_path, sanitize_filename, CaptureItemDto, SavedCapture};
