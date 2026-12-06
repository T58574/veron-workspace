//! Daily token usage tracking, per-model breakdown, and configurable timeout/budget limits.

use crate::agy::TokenUsage;
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

pub const MIN_TIMEOUT_SECS: u64 = 30;
pub const MAX_TIMEOUT_SECS: u64 = 3600;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelUsage {
    #[serde(default)]
    pub turns: u64,
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub thinking_tokens: u64,
    #[serde(default)]
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub total_tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LastTurnUsage {
    pub model: String,
    pub total_tokens: u64,
    pub output_tokens: u64,
    pub duration_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DailyUsage {
    pub date: String,
    #[serde(default)]
    pub turns: u64,
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub thinking_tokens: u64,
    #[serde(default)]
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub total_tokens: u64,
    #[serde(default)]
    pub by_model: BTreeMap<String, ModelUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_turn: Option<LastTurnUsage>,
}

impl DailyUsage {
    pub fn new(date: String) -> Self {
        Self {
            date,
            turns: 0,
            input_tokens: 0,
            output_tokens: 0,
            thinking_tokens: 0,
            cache_read_tokens: 0,
            total_tokens: 0,
            by_model: BTreeMap::new(),
            last_turn: None,
        }
    }

    pub fn top_models(&self, limit: usize) -> Vec<(&str, &ModelUsage)> {
        let mut items: Vec<(&str, &ModelUsage)> =
            self.by_model.iter().map(|(k, v)| (k.as_str(), v)).collect();
        items.sort_by(|a, b| {
            b.1.total_tokens
                .cmp(&a.1.total_tokens)
                .then_with(|| b.1.turns.cmp(&a.1.turns))
                .then_with(|| a.0.cmp(b.0))
        });
        items.truncate(limit);
        items
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetExceeded {
    pub used: u64,
    pub limit: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct UsageFile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    timeout_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    daily_token_limit: Option<u64>,
    #[serde(default)]
    daily: Option<DailyUsage>,
}

pub struct UsageStore {
    path: PathBuf,
    inner: Mutex<UsageFile>,
}

fn local_today() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

impl UsageStore {
    pub fn load(path: PathBuf) -> Self {
        let data = std::fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<UsageFile>(&raw).ok())
            .unwrap_or_default();
        Self {
            path,
            inner: Mutex::new(data),
        }
    }

    fn save_locked(&self, data: &UsageFile) -> Result<(), String> {
        let json = serde_json::to_string_pretty(data)
            .map_err(|e| format!("Failed to serialize usage: {}", e))?;
        crate::config::write_private_atomic(&self.path, json.as_bytes())
    }

    fn ensure_date<'a>(data: &'a mut UsageFile, date: &str) -> &'a mut DailyUsage {
        let needs_reset = data.daily.as_ref().is_none_or(|d| d.date != date);
        if needs_reset {
            data.daily = Some(DailyUsage::new(date.to_string()));
        }
        data.daily.as_mut().expect("daily initialized")
    }

    pub fn get_today(&self) -> DailyUsage {
        self.get_for_date(&local_today())
    }

    pub fn get_for_date(&self, date: &str) -> DailyUsage {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Self::ensure_date(&mut guard, date).clone()
    }

    pub fn record_turn(
        &self,
        model_label: &str,
        usage: &TokenUsage,
        duration_secs: u64,
    ) -> Result<DailyUsage, String> {
        self.record_turn_for_date(&local_today(), model_label, usage, duration_secs)
    }

    pub fn record_turn_for_date(
        &self,
        date: &str,
        model_label: &str,
        usage: &TokenUsage,
        duration_secs: u64,
    ) -> Result<DailyUsage, String> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let daily = Self::ensure_date(&mut guard, date);

        let total = usage.effective_total();
        daily.turns = daily.turns.saturating_add(1);
        daily.input_tokens = daily.input_tokens.saturating_add(usage.input_tokens);
        daily.output_tokens = daily.output_tokens.saturating_add(usage.output_tokens);
        daily.thinking_tokens = daily.thinking_tokens.saturating_add(usage.thinking_tokens);
        daily.cache_read_tokens = daily
            .cache_read_tokens
            .saturating_add(usage.cache_read_tokens);
        daily.total_tokens = daily.total_tokens.saturating_add(total);

        let key = {
            let trimmed = model_label.trim();
            if trimmed.is_empty() {
                "default".to_string()
            } else {
                trimmed.to_string()
            }
        };

        let entry = daily.by_model.entry(key.clone()).or_default();
        entry.turns = entry.turns.saturating_add(1);
        entry.input_tokens = entry.input_tokens.saturating_add(usage.input_tokens);
        entry.output_tokens = entry.output_tokens.saturating_add(usage.output_tokens);
        entry.thinking_tokens = entry.thinking_tokens.saturating_add(usage.thinking_tokens);
        entry.cache_read_tokens = entry
            .cache_read_tokens
            .saturating_add(usage.cache_read_tokens);
        entry.total_tokens = entry.total_tokens.saturating_add(total);

        daily.last_turn = Some(LastTurnUsage {
            model: key,
            total_tokens: total,
            output_tokens: usage.output_tokens,
            duration_secs,
        });

        let snapshot = daily.clone();
        self.save_locked(&guard)?;
        Ok(snapshot)
    }

    pub fn reset_today(&self) -> Result<(), String> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.daily = Some(DailyUsage::new(local_today()));
        self.save_locked(&guard)
    }

    pub fn effective_timeout_secs(&self, default_timeout: u64) -> u64 {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .timeout_secs
            .unwrap_or(default_timeout)
            .clamp(MIN_TIMEOUT_SECS, MAX_TIMEOUT_SECS)
    }

    pub fn set_timeout_secs(&self, secs: Option<u64>) -> Result<Option<u64>, String> {
        let normalized = match secs {
            Some(s) => {
                if !(MIN_TIMEOUT_SECS..=MAX_TIMEOUT_SECS).contains(&s) {
                    return Err(format!(
                        "Timeout must be between {}s and {}s",
                        MIN_TIMEOUT_SECS, MAX_TIMEOUT_SECS
                    ));
                }
                Some(s)
            }
            None => None,
        };
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.timeout_secs = normalized;
        self.save_locked(&guard)?;
        Ok(normalized)
    }

    pub fn effective_daily_limit(&self, default_limit: u64) -> u64 {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.daily_token_limit.unwrap_or(default_limit)
    }

    pub fn set_daily_limit(&self, limit: Option<u64>) -> Result<Option<u64>, String> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.daily_token_limit = limit;
        self.save_locked(&guard)?;
        Ok(limit)
    }

    pub fn check_budget(&self, default_limit: u64) -> Result<(), BudgetExceeded> {
        self.check_budget_for_date(&local_today(), default_limit)
    }

    pub fn check_budget_for_date(
        &self,
        date: &str,
        default_limit: u64,
    ) -> Result<(), BudgetExceeded> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let limit = guard.daily_token_limit.unwrap_or(default_limit);
        if limit == 0 {
            return Ok(());
        }
        let used = Self::ensure_date(&mut guard, date).total_tokens;
        if used >= limit {
            Err(BudgetExceeded { used, limit })
        } else {
            Ok(())
        }
    }
}

/// Formats token counts compactly (`850`, `42.3k`, `1.25M`).
pub fn format_tokens(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.2}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

/// Parses human-friendly token budget specs (`0`, `off`, `unlimited`, `500k`, `2m`, `1500000`).
pub fn parse_token_budget(raw: &str) -> Result<u64, String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return Err("Budget value cannot be empty".to_string());
    }
    if matches!(
        trimmed.as_str(),
        "0" | "off" | "none" | "unlimited" | "inf" | "∞"
    ) {
        return Ok(0);
    }
    let cleaned = trimmed.replace(['_', ',', ' '], "");
    if let Some(num) = cleaned.strip_suffix('m') {
        let val: f64 = num
            .parse()
            .map_err(|_| format!("Invalid token budget: {}", raw))?;
        if !val.is_finite() || val < 0.0 {
            return Err(format!("Invalid token budget: {}", raw));
        }
        return Ok((val * 1_000_000.0).round() as u64);
    }
    if let Some(num) = cleaned.strip_suffix('k') {
        let val: f64 = num
            .parse()
            .map_err(|_| format!("Invalid token budget: {}", raw))?;
        if !val.is_finite() || val < 0.0 {
            return Err(format!("Invalid token budget: {}", raw));
        }
        return Ok((val * 1_000.0).round() as u64);
    }
    cleaned
        .parse::<u64>()
        .map_err(|_| format!("Invalid token budget: {}", raw))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_store_persists_per_model_stats_and_rolls_over_daily() {
        let dir = std::env::temp_dir().join(format!("vb_usage_{}", uuid::Uuid::new_v4()));
        let path = dir.join("usage.json");
        let store = UsageStore::load(path.clone());

        let u1 = TokenUsage {
            input_tokens: 1_000,
            output_tokens: 400,
            thinking_tokens: 200,
            cache_read_tokens: 300,
            total_tokens: 1_600,
        };
        let u2 = TokenUsage {
            input_tokens: 5_000,
            output_tokens: 1_000,
            thinking_tokens: 0,
            cache_read_tokens: 2_000,
            total_tokens: 6_000,
        };

        store
            .record_turn_for_date("2026-12-01", "gemini-3-pro", &u1, 4)
            .unwrap();
        store
            .record_turn_for_date("2026-12-01", "claude-sonnet", &u2, 7)
            .unwrap();
        store.set_timeout_secs(Some(300)).unwrap();
        store.set_daily_limit(Some(10_000)).unwrap();

        let reloaded = UsageStore::load(path);
        let day1 = reloaded.get_for_date("2026-12-01");
        assert_eq!(day1.turns, 2);
        assert_eq!(day1.input_tokens, 6_000);
        assert_eq!(day1.output_tokens, 1_400);
        assert_eq!(day1.thinking_tokens, 200);
        assert_eq!(day1.cache_read_tokens, 2_300);
        assert_eq!(day1.total_tokens, 7_600);
        assert_eq!(reloaded.effective_timeout_secs(180), 300);
        assert_eq!(reloaded.effective_daily_limit(0), 10_000);

        let top = day1.top_models(5);
        assert_eq!(top.len(), 2);
        assert_eq!(top[0].0, "claude-sonnet");
        assert_eq!(top[0].1.total_tokens, 6_000);
        assert_eq!(top[1].0, "gemini-3-pro");

        // Budget still ok (7600 < 10000)
        assert!(reloaded.check_budget_for_date("2026-12-01", 0).is_ok());

        // Exceed budget
        reloaded
            .record_turn_for_date("2026-12-01", "claude-sonnet", &u2, 5)
            .unwrap();
        let err = reloaded.check_budget_for_date("2026-12-01", 0).unwrap_err();
        assert_eq!(err.used, 13_600);
        assert_eq!(err.limit, 10_000);

        // Next day rolls over automatically and budget is clear again
        let day2 = reloaded.get_for_date("2026-12-02");
        assert_eq!(day2.turns, 0);
        assert_eq!(day2.total_tokens, 0);
        assert!(day2.by_model.is_empty());
        assert!(reloaded.check_budget_for_date("2026-12-02", 0).is_ok());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn timeout_validation_and_token_formatting() {
        let dir = std::env::temp_dir().join(format!("vb_usage_lim_{}", uuid::Uuid::new_v4()));
        let store = UsageStore::load(dir.join("usage.json"));

        assert!(store.set_timeout_secs(Some(10)).is_err());
        assert!(store.set_timeout_secs(Some(9999)).is_err());
        assert_eq!(store.set_timeout_secs(Some(180)).unwrap(), Some(180));

        assert_eq!(format_tokens(0), "0");
        assert_eq!(format_tokens(999), "999");
        assert_eq!(format_tokens(1_500), "1.5k");
        assert_eq!(format_tokens(2_500_000), "2.50M");

        assert_eq!(parse_token_budget("unlimited").unwrap(), 0);
        assert_eq!(parse_token_budget("off").unwrap(), 0);
        assert_eq!(parse_token_budget("500k").unwrap(), 500_000);
        assert_eq!(parse_token_budget("2.5M").unwrap(), 2_500_000);
        assert_eq!(parse_token_budget("1_000_000").unwrap(), 1_000_000);
        assert!(parse_token_budget("abc").is_err());

        let _ = std::fs::remove_dir_all(dir);
    }
}
