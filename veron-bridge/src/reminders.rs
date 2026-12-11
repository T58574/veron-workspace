use chrono::{DateTime, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reminder {
    pub id: String,
    pub chat_id: i64,
    pub due_at: DateTime<Utc>,
    pub text: String,
    pub created_at: DateTime<Utc>,
}

pub struct RemindersStore {
    path: PathBuf,
}

impl RemindersStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn list(&self) -> Vec<Reminder> {
        let Ok(raw) = std::fs::read_to_string(&self.path) else {
            return Vec::new();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    fn save(&self, items: &[Reminder]) -> Result<(), String> {
        let json = serde_json::to_string_pretty(items)
            .map_err(|e| format!("Failed to serialize reminders: {}", e))?;
        crate::config::write_private_atomic(&self.path, json.as_bytes())
    }

    pub fn remove_by_id(&self, id: &str) -> Result<bool, String> {
        let items = self.list();
        let before = items.len();
        let remaining: Vec<_> = items.into_iter().filter(|r| r.id != id).collect();
        if remaining.len() == before {
            return Ok(false);
        }
        self.save(&remaining)?;
        Ok(true)
    }

    pub fn add(
        &self,
        chat_id: i64,
        due_at: DateTime<Utc>,
        text: String,
    ) -> Result<Reminder, String> {
        let mut items = self.list();
        let item = Reminder {
            id: uuid::Uuid::new_v4().to_string(),
            chat_id,
            due_at,
            text,
            created_at: Utc::now(),
        };
        items.push(item.clone());
        items.sort_by_key(|r| r.due_at);
        self.save(&items)?;
        Ok(item)
    }

    /// Returns due reminders without deleting them so callers can acknowledge
    /// delivery only after Telegram confirms receipt.
    pub fn peek_due(&self, now: DateTime<Utc>) -> Vec<Reminder> {
        self.list()
            .into_iter()
            .filter(|r| r.due_at <= now)
            .collect()
    }

    /// Removes reminders whose IDs were successfully delivered.
    pub fn ack_delivered(&self, ids: &[String]) -> Result<(), String> {
        if ids.is_empty() {
            return Ok(());
        }
        let remaining: Vec<_> = self
            .list()
            .into_iter()
            .filter(|r| !ids.iter().any(|id| id == &r.id))
            .collect();
        self.save(&remaining)
    }

    pub fn pop_due(&self, now: DateTime<Utc>) -> Vec<Reminder> {
        let items = self.list();
        if items.is_empty() {
            return Vec::new();
        }
        let (due, remaining): (Vec<_>, Vec<_>) = items.into_iter().partition(|r| r.due_at <= now);
        if !due.is_empty() {
            if let Err(err) = self.save(&remaining) {
                tracing::warn!("Failed to persist reminders after pop_due: {}", err);
            }
        }
        due
    }
}

/// Parses relative (`30m`, `2h`, `1d`), time-of-day (`18:30`, `tomorrow 10:00`, `завтра 10:00`),
/// or absolute (`YYYY-MM-DD HH:MM`) specs into `(DateTime<Utc>, body)`.
pub fn parse_reminder_spec(spec: &str) -> Result<(DateTime<Utc>, String), String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("Reminder spec is empty. Example: 30m Check build".to_string());
    }
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    let now_local = Local::now();

    // 1. Relative: 30m, 2h, 1d, 45s
    if let Some(delta) = parse_relative_duration(parts[0]) {
        let body = parts[1..].join(" ");
        if body.trim().is_empty() {
            return Err("Reminder text is missing".to_string());
        }
        return Ok(((now_local + delta).with_timezone(&Utc), body));
    }

    // 2. "tomorrow HH:MM text" / "завтра HH:MM text" (Unicode case-insensitive)
    let first_lower = parts[0].to_lowercase();
    if (first_lower == "tomorrow" || first_lower == "завтра") && parts.len() >= 3 {
        if let Ok(t) = NaiveTime::parse_from_str(parts[1], "%H:%M") {
            let date = (now_local + Duration::days(1)).date_naive();
            let dt = local_naive_to_utc(NaiveDateTime::new(date, t))?;
            let body = parts[2..].join(" ");
            return Ok((dt, body));
        }
    }

    // 3. "YYYY-MM-DD HH:MM text"
    if parts.len() >= 3 {
        if let (Ok(d), Ok(t)) = (
            NaiveDate::parse_from_str(parts[0], "%Y-%m-%d"),
            NaiveTime::parse_from_str(parts[1], "%H:%M"),
        ) {
            let dt = local_naive_to_utc(NaiveDateTime::new(d, t))?;
            let body = parts[2..].join(" ");
            return Ok((dt, body));
        }
    }

    // 4. "HH:MM text" (today, or tomorrow if already passed)
    if parts.len() >= 2 {
        if let Ok(t) = NaiveTime::parse_from_str(parts[0], "%H:%M") {
            let mut date = now_local.date_naive();
            let candidate = NaiveDateTime::new(date, t);
            let mut dt = local_naive_to_utc(candidate)?;
            if dt <= Utc::now() {
                date += Duration::days(1);
                dt = local_naive_to_utc(NaiveDateTime::new(date, t))?;
            }
            let body = parts[1..].join(" ");
            return Ok((dt, body));
        }
    }

    Err(format!(
        "Could not parse reminder time '{}'. Try: 30m, 2h, 18:30, tomorrow 10:00, or 2026-12-01 09:00",
        parts[0]
    ))
}

fn parse_relative_duration(token: &str) -> Option<Duration> {
    let lower = token.trim().to_lowercase();
    let unit = lower.chars().last()?;
    let num_end = lower.len().checked_sub(unit.len_utf8())?;
    if num_end == 0 {
        return None;
    }
    let value: i64 = lower[..num_end].parse().ok()?;
    if value <= 0 {
        return None;
    }
    match unit {
        's' | 'с' => Duration::try_seconds(value.min(365 * 86_400)),
        'm' | 'м' => Duration::try_minutes(value.min(365 * 1_440)),
        'h' | 'ч' => Duration::try_hours(value.min(365 * 24)),
        'd' | 'д' => Duration::try_days(value.min(365)),
        _ => None,
    }
}

fn local_naive_to_utc(naive: NaiveDateTime) -> Result<DateTime<Utc>, String> {
    match Local.from_local_datetime(&naive) {
        chrono::LocalResult::Single(dt) => Ok(dt.with_timezone(&Utc)),
        chrono::LocalResult::Ambiguous(dt, _) => Ok(dt.with_timezone(&Utc)),
        chrono::LocalResult::None => Err("Invalid local datetime".to_string()),
    }
}

/// Computes the new due timestamp and human label for a reminder snooze preset.
/// Supported presets: `"15m"`, `"1h"`, `"tom10"` (tomorrow at 10:00 local time).
pub fn compute_snooze_due(
    now_local: DateTime<Local>,
    preset: &str,
) -> Result<(DateTime<Utc>, &'static str), String> {
    match preset.trim().to_ascii_lowercase().as_str() {
        "15m" => Ok((
            (now_local + Duration::minutes(15)).with_timezone(&Utc),
            "+15m",
        )),
        "1h" => Ok(((now_local + Duration::hours(1)).with_timezone(&Utc), "+1h")),
        "tom10" => {
            let tomorrow = (now_local + Duration::days(1)).date_naive();
            let ten_am = NaiveTime::from_hms_opt(10, 0, 0)
                .ok_or_else(|| "Invalid 10:00 time".to_string())?;
            let dt = local_naive_to_utc(NaiveDateTime::new(tomorrow, ten_am))?;
            Ok((dt, "Завтра 10:00"))
        }
        other => Err(format!("Unknown snooze preset: {}", other)),
    }
}

/// Fallback extractor for snooze callbacks when the in-memory cache was cleared
/// across a daemon restart: strips the `{ reminder }` header line from the Telegram text.
pub fn extract_reminder_text_from_message(msg_text: &str) -> Option<String> {
    let trimmed = msg_text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut lines = trimmed.lines();
    let first = lines.next().unwrap_or("").trim();
    let body = if first.starts_with('{') && first.ends_with('}') {
        lines.collect::<Vec<_>>().join("\n")
    } else {
        trimmed.to_string()
    };
    let cleaned = body.trim().to_string();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_relative_and_absolute_reminders() {
        let (due, text) = parse_reminder_spec("30m Check deployment").unwrap();
        assert_eq!(text, "Check deployment");
        assert!(due > Utc::now() + Duration::minutes(29));

        // Cyrillic units must not panic on UTF-8 boundary and should parse cleanly
        let (due_ru, text_ru) = parse_reminder_spec("15м Проверить сборку").unwrap();
        assert_eq!(text_ru, "Проверить сборку");
        assert!(due_ru > Utc::now() + Duration::minutes(14));

        let (due_abs, text_abs) = parse_reminder_spec("2030-01-15 09:30 Call team").unwrap();
        assert_eq!(text_abs, "Call team");
        assert_eq!(
            due_abs
                .with_timezone(&Local)
                .format("%Y-%m-%d %H:%M")
                .to_string(),
            "2030-01-15 09:30"
        );
    }

    #[test]
    fn store_persists_pops_and_removes() {
        let dir = std::env::temp_dir().join(format!("vb_rem_{}", uuid::Uuid::new_v4()));
        let store = RemindersStore::new(dir.join("reminders.json"));

        let past = Utc::now() - Duration::minutes(5);
        let future = Utc::now() + Duration::hours(2);
        store.add(42, past, "Due now".to_string()).unwrap();
        let later = store.add(42, future, "Later".to_string()).unwrap();

        let due = store.pop_due(Utc::now());
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].text, "Due now");

        let remaining = store.list();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].text, "Later");

        assert!(store.remove_by_id(&later.id).unwrap());
        assert!(store.list().is_empty());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn compute_snooze_due_handles_all_presets() {
        let now_local = Local::now();

        let (due_15, lbl_15) = compute_snooze_due(now_local, "15m").unwrap();
        assert_eq!(lbl_15, "+15m");
        let diff_15 = (due_15 - now_local.with_timezone(&Utc)).num_seconds();
        assert!((895..=905).contains(&diff_15));

        let (due_1h, lbl_1h) = compute_snooze_due(now_local, "1h").unwrap();
        assert_eq!(lbl_1h, "+1h");
        let diff_1h = (due_1h - now_local.with_timezone(&Utc)).num_seconds();
        assert!((3595..=3605).contains(&diff_1h));

        let (due_tom, lbl_tom) = compute_snooze_due(now_local, "tom10").unwrap();
        assert_eq!(lbl_tom, "Завтра 10:00");
        let tom_local = due_tom.with_timezone(&Local);
        assert_eq!(
            tom_local.date_naive(),
            (now_local + Duration::days(1)).date_naive()
        );
        assert_eq!(tom_local.format("%H:%M").to_string(), "10:00");

        assert!(compute_snooze_due(now_local, "invalid").is_err());
    }

    #[test]
    fn extract_reminder_text_strips_hud_header() {
        assert_eq!(
            extract_reminder_text_from_message("{ reminder }\n\nCheck deploy\nLine 2").as_deref(),
            Some("Check deploy\nLine 2")
        );
        assert_eq!(
            extract_reminder_text_from_message("Plain text reminder").as_deref(),
            Some("Plain text reminder")
        );
        assert_eq!(
            extract_reminder_text_from_message("{ reminder }\n\n   "),
            None
        );
    }
}
