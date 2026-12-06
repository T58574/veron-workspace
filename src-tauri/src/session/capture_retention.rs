//! Retention policy for the local capture gallery.
//!
//! Screen captures are personal data: they show whatever was on screen when
//! they were taken. Without a bound they accumulate silently until somebody
//! opens the cleanup screen. Veron therefore applies a conservative retention
//! policy on every startup.

use super::manager::SessionManager;

/// Default maximum age of a stored capture, in days.
pub const DEFAULT_CAPTURE_RETENTION_DAYS: u64 = 14;

/// Default maximum total size of the capture gallery, in megabytes.
pub const DEFAULT_CAPTURE_MAX_TOTAL_MB: u64 = 512;

/// Resolve the retention policy.
///
/// Both limits can be tuned through the environment without a rebuild:
/// `VERON_CAPTURE_RETENTION_DAYS` and `VERON_CAPTURE_MAX_TOTAL_MB`.
/// A value of `0` disables the corresponding limit.
pub fn capture_retention_policy() -> (Option<u64>, Option<u64>) {
    let days = env_u64("VERON_CAPTURE_RETENTION_DAYS").unwrap_or(DEFAULT_CAPTURE_RETENTION_DAYS);
    let max_mb = env_u64("VERON_CAPTURE_MAX_TOTAL_MB").unwrap_or(DEFAULT_CAPTURE_MAX_TOTAL_MB);

    ((days > 0).then_some(days), (max_mb > 0).then_some(max_mb))
}

fn env_u64(key: &str) -> Option<u64> {
    std::env::var(key)
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
}

/// Apply the retention policy once. Returns the number of removed files and
/// the number of freed bytes.
pub fn apply_capture_retention(manager: &SessionManager) -> Result<(usize, u64), std::io::Error> {
    let (older_than_days, max_total_mb) = capture_retention_policy();
    manager.cleanup_captures(older_than_days, max_total_mb)
}
