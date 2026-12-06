//! Lightweight Linux VPS telemetry (CPU load, RAM, disk, host uptime).

use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct VpsTelemetry {
    pub load_1m: Option<f64>,
    pub load_5m: Option<f64>,
    pub mem_used_mb: Option<u64>,
    pub mem_total_mb: Option<u64>,
    pub disk_used_pct: Option<u8>,
    pub disk_free_gb: Option<f64>,
    pub disk_total_gb: Option<f64>,
    pub host_uptime_secs: Option<u64>,
}

impl VpsTelemetry {
    /// Collects live host metrics from `/proc` and `df -Pk`.
    pub fn collect(disk_path: &Path) -> Self {
        let (load_1m, load_5m) = std::fs::read_to_string("/proc/loadavg")
            .ok()
            .and_then(|s| parse_loadavg(&s))
            .map(|(a, b)| (Some(a), Some(b)))
            .unwrap_or((None, None));

        let (mem_used_mb, mem_total_mb) = std::fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|s| parse_meminfo(&s))
            .map(|(u, t)| (Some(u), Some(t)))
            .unwrap_or((None, None));

        let (disk_used_pct, disk_free_gb, disk_total_gb) = collect_disk_usage(disk_path)
            .map(|(p, f, t)| (Some(p), Some(f), Some(t)))
            .unwrap_or((None, None, None));

        let host_uptime_secs = std::fs::read_to_string("/proc/uptime")
            .ok()
            .and_then(|s| parse_proc_uptime(&s));

        Self {
            load_1m,
            load_5m,
            mem_used_mb,
            mem_total_mb,
            disk_used_pct,
            disk_free_gb,
            disk_total_gb,
            host_uptime_secs,
        }
    }

    /// Renders a compact one-line summary for the `/status` console HUD.
    pub fn format_compact(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let (Some(l1), Some(l5)) = (self.load_1m, self.load_5m) {
            parts.push(format!("cpu {:.2}/{:.2}", l1, l5));
        }
        if let (Some(used), Some(total)) = (self.mem_used_mb, self.mem_total_mb) {
            if total >= 1024 {
                parts.push(format!(
                    "ram {:.1}/{:.1}G",
                    used as f64 / 1024.0,
                    total as f64 / 1024.0
                ));
            } else {
                parts.push(format!("ram {}/{}M", used, total));
            }
        }
        if let (Some(pct), Some(free_gb)) = (self.disk_used_pct, self.disk_free_gb) {
            parts.push(format!("disk {}% ({:.0}G free)", pct, free_gb));
        }
        if let Some(up) = self.host_uptime_secs {
            let days = up / 86_400;
            let hours = (up % 86_400) / 3_600;
            if days > 0 {
                parts.push(format!("up {}d {}h", days, hours));
            } else {
                let mins = (up % 3_600) / 60;
                parts.push(format!("up {}h {:02}m", hours, mins));
            }
        }
        if parts.is_empty() {
            "unavailable".to_string()
        } else {
            parts.join(" · ")
        }
    }
}

/// Parses `/proc/loadavg` (`"0.12 0.18 0.21 1/234 5678"`).
pub fn parse_loadavg(raw: &str) -> Option<(f64, f64)> {
    let mut parts = raw.split_whitespace();
    let l1: f64 = parts.next()?.parse().ok()?;
    let l5: f64 = parts.next()?.parse().ok()?;
    if l1.is_finite() && l5.is_finite() {
        Some((l1, l5))
    } else {
        None
    }
}

/// Parses `/proc/meminfo` and returns `(used_mb, total_mb)`.
pub fn parse_meminfo(raw: &str) -> Option<(u64, u64)> {
    let mut total_kb: Option<u64> = None;
    let mut avail_kb: Option<u64> = None;
    let mut free_kb: u64 = 0;
    let mut buffers_kb: u64 = 0;
    let mut cached_kb: u64 = 0;

    for line in raw.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let Some(val) = rest
            .split_whitespace()
            .next()
            .and_then(|n| n.parse::<u64>().ok())
        else {
            continue;
        };
        match key.trim() {
            "MemTotal" => total_kb = Some(val),
            "MemAvailable" => avail_kb = Some(val),
            "MemFree" => free_kb = val,
            "Buffers" => buffers_kb = val,
            "Cached" => cached_kb = val,
            _ => {}
        }
    }

    let total = total_kb?;
    if total == 0 {
        return None;
    }
    let avail =
        avail_kb.unwrap_or_else(|| free_kb.saturating_add(buffers_kb).saturating_add(cached_kb));
    let used = total.saturating_sub(avail);
    Some((used / 1024, total / 1024))
}

/// Parses `/proc/uptime` (`"123456.78 987654.32"`).
pub fn parse_proc_uptime(raw: &str) -> Option<u64> {
    let first = raw.split_whitespace().next()?;
    let secs: f64 = first.parse().ok()?;
    if secs.is_finite() && secs >= 0.0 {
        Some(secs.floor() as u64)
    } else {
        None
    }
}

fn collect_disk_usage(path: &Path) -> Option<(u8, f64, f64)> {
    let target = if path.exists() { path } else { Path::new("/") };
    let out = Command::new("df").arg("-Pk").arg(target).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    parse_df_pk(&stdout)
}

/// Parses `df -Pk <path>` output into `(used_pct, free_gb, total_gb)`.
pub fn parse_df_pk(raw: &str) -> Option<(u8, f64, f64)> {
    let line = raw.lines().skip(1).find(|l| !l.trim().is_empty())?;
    let cols: Vec<&str> = line.split_whitespace().collect();
    if cols.len() < 5 {
        return None;
    }
    // Columns: Filesystem, 1024-blocks, Used, Available, Capacity, Mounted on
    let total_kb: u64 = cols[1].parse().ok()?;
    let used_kb: u64 = cols[2].parse().ok()?;
    let avail_kb: u64 = cols[3].parse().ok()?;
    if total_kb == 0 {
        return None;
    }
    let pct_from_col = cols[4]
        .trim_end_matches('%')
        .parse::<u8>()
        .ok()
        .unwrap_or_else(|| ((used_kb as f64 / total_kb as f64) * 100.0).round() as u8);
    let free_gb = avail_kb as f64 / (1024.0 * 1024.0);
    let total_gb = total_kb as f64 / (1024.0 * 1024.0);
    Some((pct_from_col.min(100), free_gb, total_gb))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_proc_files_extracts_expected_metrics() {
        assert_eq!(
            parse_loadavg("0.42 0.35 0.28 1/312 12345\n"),
            Some((0.42, 0.35))
        );
        assert_eq!(parse_loadavg("bad"), None);

        let mem = concat!(
            "MemTotal:        8192000 kB\n",
            "MemFree:         1024000 kB\n",
            "MemAvailable:    4096000 kB\n",
        );
        assert_eq!(parse_meminfo(mem), Some((4000, 8000)));

        // Fallback when MemAvailable is missing
        let old_mem = concat!(
            "MemTotal:        4096000 kB\n",
            "MemFree:         1024000 kB\n",
            "Buffers:          512000 kB\n",
            "Cached:           512000 kB\n",
        );
        assert_eq!(parse_meminfo(old_mem), Some((2000, 4000)));

        assert_eq!(parse_proc_uptime("93784.55 180000.12\n"), Some(93784));
        assert_eq!(parse_proc_uptime("invalid"), None);
    }

    #[test]
    fn parse_df_pk_and_format_compact() {
        let df = concat!(
            "Filesystem     1024-blocks      Used Available Capacity Mounted on\n",
            "/dev/vda1         41943040  14680064  27262976      35% /\n"
        );
        let (pct, free_gb, total_gb) = parse_df_pk(df).unwrap();
        assert_eq!(pct, 35);
        assert!((free_gb - 26.0).abs() < 0.01);
        assert!((total_gb - 40.0).abs() < 0.01);

        let tel = VpsTelemetry {
            load_1m: Some(0.15),
            load_5m: Some(0.22),
            mem_used_mb: Some(1536),
            mem_total_mb: Some(4096),
            disk_used_pct: Some(35),
            disk_free_gb: Some(26.0),
            disk_total_gb: Some(40.0),
            host_uptime_secs: Some(93_600), // 1d 2h
        };
        let rendered = tel.format_compact();
        assert!(rendered.contains("cpu 0.15/0.22"));
        assert!(rendered.contains("ram 1.5/4.0G"));
        assert!(rendered.contains("disk 35% (26G free)"));
        assert!(rendered.contains("up 1d 2h"));

        assert_eq!(VpsTelemetry::default().format_compact(), "unavailable");
    }
}
