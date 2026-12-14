use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct BridgeConfig {
    pub data_dir: PathBuf,
    pub telegram_bot_token: String,
    pub allowed_user_ids: HashSet<i64>,
    pub owner_chat_id: Option<i64>,
    pub veron_host: String,
    pub veron_port: u16,
    pub veron_token: String,
    pub veron_token_file: PathBuf,
    pub agy_bin: Option<String>,
    pub agy_workdir: PathBuf,
    pub agy_timeout_secs: u64,
    pub agy_daily_token_limit: u64,
    pub agy_mode: String,
    pub agy_effort: String,
    pub agy_model: Option<String>,
    pub media_max_file_mb: u64,
    pub media_max_total_mb: u64,
    pub media_retention_days: u64,
    pub groq_api_key: String,
    pub groq_chat_model: String,
    pub groq_whisper_model: String,
    pub groq_whisper_language: Option<String>,
    pub groq_whisper_prompt: Option<String>,
    pub mind_dir: PathBuf,
    pub mind_enabled: bool,
    pub bot_lang: crate::i18n::BotLang,
    pub telegram_topics_enabled: bool,
}

impl BridgeConfig {
    pub fn reminders_file(&self) -> PathBuf {
        self.data_dir.join("reminders.json")
    }

    pub fn notes_file(&self) -> PathBuf {
        self.data_dir.join("notes.json")
    }

    pub fn state_file(&self) -> PathBuf {
        self.data_dir.join("state.json")
    }

    pub fn usage_file(&self) -> PathBuf {
        self.data_dir.join("usage.json")
    }

    /// Numeric Telegram bot ID parsed at runtime from `TELEGRAM_BOT_TOKEN` (`<bot_id>:<secret>`).
    pub fn telegram_bot_id(&self) -> Option<&str> {
        let prefix = self.telegram_bot_token.trim().split(':').next()?;
        if !prefix.is_empty() && prefix.bytes().all(|b| b.is_ascii_digit()) {
            Some(prefix)
        } else {
            None
        }
    }

    /// Per-bot polling offset file so switching bot tokens never reuses a stale `update_id`.
    pub fn tg_offset_file(&self) -> PathBuf {
        match self.telegram_bot_id() {
            Some(bot_id) => self.data_dir.join(format!("tg_offset_{bot_id}.txt")),
            None => self.data_dir.join("tg_offset.txt"),
        }
    }

    pub fn media_dir(&self) -> PathBuf {
        self.data_dir.join("media")
    }

    pub fn mind_store(&self) -> crate::mind::MindStore {
        crate::mind::MindStore::new(self.mind_dir.clone())
    }

    pub fn media_policy(&self) -> crate::media::MediaPolicy {
        crate::media::MediaPolicy {
            max_file_bytes: self.media_max_file_mb.saturating_mul(1024 * 1024),
            max_total_bytes: self.media_max_total_mb.saturating_mul(1024 * 1024),
            retention_days: self.media_retention_days,
        }
    }

    /// Strictly checks numeric Telegram user_id against the allowlist.
    /// Returns false when the allowlist is empty (fail-closed).
    pub fn is_authorized(&self, user_id: Option<i64>) -> bool {
        match user_id {
            Some(id) if !self.allowed_user_ids.is_empty() => self.allowed_user_ids.contains(&id),
            _ => false,
        }
    }

    pub fn load(env_path: Option<&Path>) -> Self {
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));

        let default_env = home.join(".config").join("veron-bridge").join(".env");
        // Never fall back to an untrusted `./.env` in the current working
        // directory (which could override `AGY_BIN` or redirect tokens).
        let chosen_env = env_path
            .map(Path::to_path_buf)
            .or_else(|| {
                std::env::var("VERON_BRIDGE_ENV_FILE")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
                    .map(PathBuf::from)
            })
            .or_else(|| {
                if default_env.is_file() {
                    Some(default_env)
                } else {
                    None
                }
            });

        let dotenv = chosen_env
            .as_deref()
            .map(parse_env_file)
            .unwrap_or_default();

        let get = |key: &str, default: &str| -> String {
            if let Ok(v) = std::env::var(key) {
                if !v.is_empty() {
                    return v;
                }
            }
            dotenv
                .get(key)
                .cloned()
                .unwrap_or_else(|| default.to_string())
        };

        let expand = |raw: &str| -> PathBuf {
            let trimmed = raw.trim();
            if trimmed == "~" {
                home.clone()
            } else if let Some(rest) = trimmed.strip_prefix("~/") {
                home.join(rest)
            } else {
                PathBuf::from(trimmed)
            }
        };

        let data_raw = get("DATA_DIR", "");
        let data_dir = if data_raw.trim().is_empty() {
            home.join(".local").join("share").join("veron-bridge")
        } else {
            expand(&data_raw)
        };

        let allowed_list = parse_i64_list(&get("ALLOWED_USER_IDS", ""));
        let allowed_user_ids: HashSet<i64> = allowed_list.iter().copied().collect();
        let owner_chat_id = get("OWNER_CHAT_ID", "")
            .trim()
            .parse::<i64>()
            .ok()
            .or_else(|| allowed_list.first().copied());

        let veron_host = get("VERON_HOST", "127.0.0.1");
        let veron_port = get("VERON_PORT", "4567")
            .trim()
            .parse::<u16>()
            .unwrap_or(4567);
        let veron_token = get("VERON_TOKEN", "");
        let token_file_raw = get("VERON_TOKEN_FILE", "~/.veron/token");
        let veron_token_file = expand(&token_file_raw);

        let agy_bin_raw = get("AGY_BIN", "");
        let agy_bin = if agy_bin_raw.trim().is_empty() {
            let local_agy = home.join(".local").join("bin").join("agy");
            if local_agy.is_file() {
                Some(local_agy.to_string_lossy().to_string())
            } else {
                None
            }
        } else {
            let trimmed = agy_bin_raw.trim();
            if trimmed == "agy" {
                let local_agy = home.join(".local").join("bin").join("agy");
                if local_agy.is_file() {
                    Some(local_agy.to_string_lossy().to_string())
                } else {
                    Some(trimmed.to_string())
                }
            } else {
                Some(expand(trimmed).to_string_lossy().to_string())
            }
        };

        let agy_workdir_raw = get("AGY_WORKDIR", "");
        let agy_workdir = if agy_workdir_raw.trim().is_empty() {
            home.clone()
        } else {
            expand(&agy_workdir_raw)
        };

        let agy_timeout_secs = get("AGY_TIMEOUT_SECONDS", "180")
            .trim()
            .parse::<u64>()
            .unwrap_or(180);
        let agy_daily_token_limit = get("AGY_DAILY_TOKEN_LIMIT", "0")
            .trim()
            .parse::<u64>()
            .unwrap_or(0);
        let agy_mode = {
            let raw = get("AGY_MODE", "accept-edits");
            let t = raw.trim();
            if t.is_empty() {
                "accept-edits".to_string()
            } else {
                t.to_string()
            }
        };
        let agy_effort = {
            let raw = get("AGY_EFFORT", "medium");
            let t = raw.trim();
            if t.is_empty() {
                "medium".to_string()
            } else {
                t.to_string()
            }
        };
        let agy_model = {
            let raw = get("AGY_MODEL", "");
            let t = raw.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        };

        let media_max_file_mb = get(
            "MEDIA_MAX_FILE_MB",
            &crate::media::DEFAULT_MAX_FILE_MB.to_string(),
        )
        .trim()
        .parse::<u64>()
        .unwrap_or(crate::media::DEFAULT_MAX_FILE_MB);
        let media_max_total_mb = get(
            "MEDIA_MAX_TOTAL_MB",
            &crate::media::DEFAULT_MAX_TOTAL_MB.to_string(),
        )
        .trim()
        .parse::<u64>()
        .unwrap_or(crate::media::DEFAULT_MAX_TOTAL_MB);
        let media_retention_days = get(
            "MEDIA_RETENTION_DAYS",
            &crate::media::DEFAULT_RETENTION_DAYS.to_string(),
        )
        .trim()
        .parse::<u64>()
        .unwrap_or(crate::media::DEFAULT_RETENTION_DAYS);

        let groq_api_key = get("GROQ_API_KEY", "").trim().to_string();
        let groq_chat_model = {
            let raw = get("GROQ_CHAT_MODEL", crate::groq::DEFAULT_CHAT_MODEL);
            let t = raw.trim();
            if t.is_empty() {
                crate::groq::DEFAULT_CHAT_MODEL.to_string()
            } else {
                t.to_string()
            }
        };
        let groq_whisper_model = {
            let raw = get("GROQ_WHISPER_MODEL", crate::groq::DEFAULT_WHISPER_MODEL);
            let t = raw.trim();
            if t.is_empty() {
                crate::groq::DEFAULT_WHISPER_MODEL.to_string()
            } else {
                t.to_string()
            }
        };
        let groq_whisper_language = {
            let raw = get("GROQ_WHISPER_LANGUAGE", "");
            let t = raw.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        };
        let groq_whisper_prompt = {
            let raw = get("GROQ_WHISPER_PROMPT", "");
            let t = raw.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        };

        let mind_dir_raw = get("VERON_MIND_DIR", "");
        let mind_dir = if mind_dir_raw.trim().is_empty() {
            home.join(".local").join("share").join("veron-mind")
        } else {
            expand(&mind_dir_raw)
        };
        let mind_enabled = parse_bool(&get("VERON_MIND_ENABLED", "true"), true);
        let bot_lang = crate::i18n::BotLang::parse(&get("BOT_LANG", "en")).unwrap_or_default();
        let telegram_topics_enabled = parse_bool(&get("TELEGRAM_TOPICS_ENABLED", "false"), false);

        Self {
            data_dir,
            telegram_bot_token: get("TELEGRAM_BOT_TOKEN", ""),
            allowed_user_ids,
            owner_chat_id,
            veron_host,
            veron_port,
            veron_token,
            veron_token_file,
            agy_bin,
            agy_workdir,
            agy_timeout_secs,
            agy_daily_token_limit,
            agy_mode,
            agy_effort,
            agy_model,
            media_max_file_mb,
            media_max_total_mb,
            media_retention_days,
            groq_api_key,
            groq_chat_model,
            groq_whisper_model,
            groq_whisper_language,
            groq_whisper_prompt,
            mind_dir,
            mind_enabled,
            bot_lang,
            telegram_topics_enabled,
        }
    }
}

pub fn parse_env_file(path: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(content) = std::fs::read_to_string(path) else {
        return map;
    };
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let mut val = val.trim();
        if val.len() >= 2
            && ((val.starts_with('"') && val.ends_with('"'))
                || (val.starts_with('\'') && val.ends_with('\'')))
        {
            val = &val[1..val.len() - 1];
        }
        if !key.is_empty() {
            map.insert(key.to_string(), val.to_string());
        }
    }
    map
}

pub fn parse_i64_list(raw: &str) -> Vec<i64> {
    raw.split(',')
        .filter_map(|part| part.trim().parse::<i64>().ok())
        .collect()
}

pub fn parse_bool(raw: &str, default: bool) -> bool {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => true,
        "0" | "false" | "no" | "off" => false,
        _ => default,
    }
}

/// Atomically writes private state/data files using a unique temp file and rename.
/// On Unix, tightens parent directory permissions to `0700` and file permissions to `0600`
/// before renaming into place.
pub fn write_private_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create dir {}: {}", parent.display(), e))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
            }
        }
    }
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| format!("{}.{}.tmp", s, uuid::Uuid::new_v4()))
        .unwrap_or_else(|| format!("{}.tmp", uuid::Uuid::new_v4()));
    let tmp = path.with_extension(ext);
    if let Err(err) = std::fs::write(&tmp, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Failed to write temp file: {}", err));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(err) = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600)) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("Failed to set 0600 permissions: {}", err));
        }
    }
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Failed to commit file: {}", err));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_env_handles_quotes_and_comments() {
        let dir = std::env::temp_dir().join(format!("vb_cfg_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(".env");
        std::fs::write(
            &file,
            "# comment\nTELEGRAM_BOT_TOKEN=\"123:abc\"\nALLOWED_USER_IDS=111, 222\nSINGLE='val'\n",
        )
        .unwrap();

        let parsed = parse_env_file(&file);
        assert_eq!(
            parsed.get("TELEGRAM_BOT_TOKEN").map(String::as_str),
            Some("123:abc")
        );
        assert_eq!(
            parsed.get("ALLOWED_USER_IDS").map(String::as_str),
            Some("111, 222")
        );
        assert_eq!(parsed.get("SINGLE").map(String::as_str), Some("val"));
        let ids = parse_i64_list(parsed.get("ALLOWED_USER_IDS").unwrap());
        assert_eq!(ids, vec![111, 222]);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn authorization_fails_closed() {
        let mut cfg = BridgeConfig::load(Some(Path::new("/nonexistent/.env")));
        cfg.allowed_user_ids.clear();
        assert!(!cfg.is_authorized(Some(12345)));
        assert!(!cfg.is_authorized(None));
        cfg.allowed_user_ids.insert(12345);
        assert!(cfg.is_authorized(Some(12345)));
        assert!(!cfg.is_authorized(Some(99999)));
    }

    #[test]
    fn media_policy_uses_defaults_and_env_overrides() {
        let dir = std::env::temp_dir().join(format!("vb_media_cfg_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(".env");
        std::fs::write(
            &file,
            "MEDIA_MAX_FILE_MB=12\nMEDIA_MAX_TOTAL_MB=128\nMEDIA_RETENTION_DAYS=3\n",
        )
        .unwrap();

        let cfg = BridgeConfig::load(Some(&file));
        let policy = cfg.media_policy();
        assert_eq!(policy.max_file_bytes, 12 * 1024 * 1024);
        assert_eq!(policy.max_total_bytes, 128 * 1024 * 1024);
        assert_eq!(policy.retention_days, 3);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn groq_whisper_config_loads_defaults_and_overrides() {
        let dir = std::env::temp_dir().join(format!("vb_groq_cfg_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(".env");
        std::fs::write(
            &file,
            "GROQ_API_KEY=gsk_demo\nGROQ_CHAT_MODEL=llama-3.1-8b-instant\nGROQ_WHISPER_MODEL=whisper-large-v3\nGROQ_WHISPER_LANGUAGE=ru\nGROQ_WHISPER_PROMPT=\"Veron, Tokio\"\n",
        )
        .unwrap();

        let cfg = BridgeConfig::load(Some(&file));
        assert_eq!(cfg.groq_api_key, "gsk_demo");
        assert_eq!(cfg.groq_chat_model, "llama-3.1-8b-instant");
        assert_eq!(cfg.groq_whisper_model, "whisper-large-v3");
        assert_eq!(cfg.groq_whisper_language.as_deref(), Some("ru"));
        assert_eq!(cfg.groq_whisper_prompt.as_deref(), Some("Veron, Tokio"));

        let empty_cfg = BridgeConfig::load(Some(Path::new("/nonexistent/.env")));
        assert_eq!(empty_cfg.groq_chat_model, crate::groq::DEFAULT_CHAT_MODEL);
        assert_eq!(
            empty_cfg.groq_whisper_model,
            crate::groq::DEFAULT_WHISPER_MODEL
        );

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn daily_token_limit_loads_from_env() {
        let dir = std::env::temp_dir().join(format!("vb_lim_cfg_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(".env");
        std::fs::write(&file, "AGY_DAILY_TOKEN_LIMIT=2000000\n").unwrap();

        let cfg = BridgeConfig::load(Some(&file));
        assert_eq!(cfg.agy_daily_token_limit, 2_000_000);
        assert!(cfg.usage_file().ends_with("usage.json"));
        assert!(cfg.notes_file().ends_with("notes.json"));

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn write_private_atomic_enforces_permissions_and_leaves_no_tmp() {
        let dir = std::env::temp_dir().join(format!("vb_atomic_{}", uuid::Uuid::new_v4()));
        let target = dir.join("nested").join("state.json");

        write_private_atomic(&target, br#"{"v":1}"#).unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), r#"{"v":1}"#);

        // Overwrite atomically
        write_private_atomic(&target, br#"{"v":2}"#).unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), r#"{"v":2}"#);

        // No leftover .tmp files in parent dir
        let entries: Vec<_> = std::fs::read_dir(target.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(entries.len(), 1);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let file_mode = std::fs::metadata(&target).unwrap().permissions().mode() & 0o777;
            let dir_mode = std::fs::metadata(target.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(file_mode, 0o600);
            assert_eq!(dir_mode, 0o700);
        }

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn mind_config_loads_defaults_and_overrides() {
        let dir = std::env::temp_dir().join(format!("vb_mind_cfg_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(".env");
        let custom_mind = dir.join("custom-mind");
        std::fs::write(
            &file,
            format!(
                "VERON_MIND_DIR={}\nVERON_MIND_ENABLED=false\n",
                custom_mind.display()
            ),
        )
        .unwrap();

        let cfg = BridgeConfig::load(Some(&file));
        assert_eq!(cfg.mind_dir, custom_mind);
        assert!(!cfg.mind_enabled);
        assert_eq!(cfg.mind_store().root(), custom_mind.as_path());

        let default_cfg = BridgeConfig::load(Some(Path::new("/nonexistent/.env")));
        assert!(default_cfg.mind_enabled);
        assert!(default_cfg.mind_dir.ends_with("veron-mind"));

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn tg_offset_file_is_scoped_by_bot_id_and_rejects_non_numeric_prefixes() {
        let mut cfg = BridgeConfig::load(Some(Path::new("/nonexistent/.env")));
        cfg.data_dir = PathBuf::from("/tmp/vb-data");

        cfg.telegram_bot_token = "123456789:example_secret_token".to_string();
        assert_eq!(cfg.telegram_bot_id(), Some("123456789"));
        assert_eq!(
            cfg.tg_offset_file(),
            PathBuf::from("/tmp/vb-data/tg_offset_123456789.txt")
        );

        cfg.telegram_bot_token = "987654321:another_secret".to_string();
        assert_eq!(
            cfg.tg_offset_file(),
            PathBuf::from("/tmp/vb-data/tg_offset_987654321.txt")
        );

        cfg.telegram_bot_token = "../traversal:secret".to_string();
        assert_eq!(cfg.telegram_bot_id(), None);
        assert_eq!(
            cfg.tg_offset_file(),
            PathBuf::from("/tmp/vb-data/tg_offset.txt")
        );

        cfg.telegram_bot_token.clear();
        assert_eq!(cfg.telegram_bot_id(), None);
        assert_eq!(
            cfg.tg_offset_file(),
            PathBuf::from("/tmp/vb-data/tg_offset.txt")
        );
    }

    #[test]
    fn bot_lang_and_topics_load_defaults_and_overrides() {
        let dir = std::env::temp_dir().join(format!("vb_lang_cfg_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(".env");
        std::fs::write(&file, "BOT_LANG=ru\nTELEGRAM_TOPICS_ENABLED=true\n").unwrap();

        let cfg = BridgeConfig::load(Some(&file));
        assert_eq!(cfg.bot_lang, crate::i18n::BotLang::Ru);
        assert!(cfg.telegram_topics_enabled);

        let default_cfg = BridgeConfig::load(Some(Path::new("/nonexistent/.env")));
        assert_eq!(default_cfg.bot_lang, crate::i18n::BotLang::En);
        assert!(!default_cfg.telegram_topics_enabled);

        let _ = std::fs::remove_dir_all(dir);
    }
}
