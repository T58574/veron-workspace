//! Retention policy for local and remote capture galleries.
//!
//! Screen captures are personal data: they show whatever was on screen when
//! they were taken. Veron enforces a short configurable TTL (default 24 hours)
//! and size bound locally, and also prunes expired captures on configured
//! remote SSH servers under whichever user and workspace they were uploaded to.

use super::manager::SessionManager;

/// Default maximum age of a stored capture, in hours (24h).
pub const DEFAULT_CAPTURE_RETENTION_HOURS: u64 = 24;

/// Default maximum total size of the capture gallery, in megabytes.
pub const DEFAULT_CAPTURE_MAX_TOTAL_MB: u64 = 512;

/// Resolve the retention policy in `(older_than_hours, max_total_mb)`.
///
/// Priority:
/// 1. `VERON_CAPTURE_RETENTION_HOURS` env var
/// 2. `VERON_CAPTURE_RETENTION_DAYS` env var (converted to hours)
/// 3. `settings.capture_ttl_hours` persisted in Veron settings
///
/// A value of `0` disables the corresponding limit.
pub fn capture_retention_policy_for(manager: &SessionManager) -> (Option<u64>, Option<u64>) {
    let hours = env_u64("VERON_CAPTURE_RETENTION_HOURS")
        .or_else(|| env_u64("VERON_CAPTURE_RETENTION_DAYS").map(|d| d.saturating_mul(24)))
        .unwrap_or_else(|| manager.get_settings().capture_ttl_hours);

    let max_mb = env_u64("VERON_CAPTURE_MAX_TOTAL_MB").unwrap_or(DEFAULT_CAPTURE_MAX_TOTAL_MB);

    ((hours > 0).then_some(hours), (max_mb > 0).then_some(max_mb))
}

#[allow(dead_code)]
pub fn capture_retention_policy() -> (Option<u64>, Option<u64>) {
    let hours = env_u64("VERON_CAPTURE_RETENTION_HOURS")
        .or_else(|| env_u64("VERON_CAPTURE_RETENTION_DAYS").map(|d| d.saturating_mul(24)))
        .unwrap_or(DEFAULT_CAPTURE_RETENTION_HOURS);
    let max_mb = env_u64("VERON_CAPTURE_MAX_TOTAL_MB").unwrap_or(DEFAULT_CAPTURE_MAX_TOTAL_MB);
    ((hours > 0).then_some(hours), (max_mb > 0).then_some(max_mb))
}

fn env_u64(key: &str) -> Option<u64> {
    std::env::var(key)
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
}

/// Apply the local retention policy once. Returns `(deleted_count, freed_bytes)`.
pub fn apply_capture_retention(manager: &SessionManager) -> Result<(usize, u64), std::io::Error> {
    let (older_than_hours, max_total_mb) = capture_retention_policy_for(manager);
    let (deleted, freed) = manager.cleanup_captures_by_hours(older_than_hours, max_total_mb)?;
    if deleted > 0 {
        manager.record_local_cleanup_stats(deleted as u64, freed);
    }
    Ok((deleted, freed))
}

/// Apply remote TTL auto-cleanup across all configured SSH servers when enabled.
/// Returns `(total_deleted, total_freed_bytes)`.
pub fn apply_remote_capture_retention(manager: &SessionManager) -> (usize, u64) {
    let settings = manager.get_settings();
    if !settings.capture_auto_clean_remote {
        return (0, 0);
    }
    let (older_than_hours, _) = capture_retention_policy_for(manager);
    let Some(hours) = older_than_hours else {
        return (0, 0);
    };

    let servers = manager.get_servers();
    let mut total_deleted = 0usize;
    let mut total_freed = 0u64;

    for server in servers {
        match crate::captures::prune_remote_captures(&server, hours) {
            Ok(res) if res.deleted_count > 0 => {
                total_deleted += res.deleted_count;
                total_freed += res.freed_bytes;
                tracing::info!(
                    server = %server.name,
                    deleted = res.deleted_count,
                    freed = res.freed_bytes,
                    "Remote capture TTL cleanup removed expired files"
                );
            }
            Ok(_) => {}
            Err(err) => {
                tracing::debug!(
                    server = %server.name,
                    error = %err,
                    "Skipped remote capture TTL cleanup (server unreachable or busy)"
                );
            }
        }
    }

    if total_deleted > 0 {
        manager.record_remote_cleanup_stats(total_deleted as u64, total_freed);
    }
    (total_deleted, total_freed)
}
