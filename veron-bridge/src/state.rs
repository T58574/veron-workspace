use crate::i18n::BotLang;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;

pub const DEFAULT_THREAD: &str = "main";
pub const TOPIC_THREAD_PREFIX: &str = "topic:";
const MAX_THREAD_NAME_CHARS: usize = 24;
const MAX_THREAD_NAME_BYTES: usize = 40;

fn default_thread_name() -> String {
    DEFAULT_THREAD.to_string()
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ChatEngine {
    #[default]
    Agy,
    Groq,
}

impl ChatEngine {
    pub fn label(self) -> &'static str {
        match self {
            ChatEngine::Agy => "AGY",
            ChatEngine::Groq => "GROQ",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "agy" | "agent" | "full" => Some(ChatEngine::Agy),
            "groq" | "fast" | "chat" => Some(ChatEngine::Groq),
            _ => None,
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            ChatEngine::Agy => ChatEngine::Groq,
            ChatEngine::Groq => ChatEngine::Agy,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ThreadState {
    #[serde(default)]
    pub conversation_id: Option<String>,
    #[serde(default)]
    pub turns: u64,
    #[serde(default)]
    pub updated_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadSummary {
    pub name: String,
    pub conversation_id: Option<String>,
    pub turns: u64,
    pub updated_at: Option<i64>,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatSession {
    /// Legacy single-conversation field, migrated into `threads["main"]` on load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub engine: ChatEngine,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<BotLang>,
    #[serde(default = "default_thread_name")]
    pub active_thread: String,
    #[serde(default)]
    pub threads: BTreeMap<String, ThreadState>,
}

impl Default for ChatSession {
    fn default() -> Self {
        Self {
            conversation_id: None,
            model: None,
            effort: None,
            engine: ChatEngine::Agy,
            lang: None,
            active_thread: default_thread_name(),
            threads: BTreeMap::new(),
        }
    }
}

impl ChatSession {
    fn normalize_legacy(&mut self) {
        if self.active_thread.trim().is_empty() {
            self.active_thread = default_thread_name();
        }
        if let Some(legacy_cid) = self.conversation_id.take() {
            let entry = self.threads.entry(default_thread_name()).or_default();
            if entry.conversation_id.is_none() {
                entry.conversation_id = Some(legacy_cid);
            }
        }
    }

    pub fn thread_conversation_id(&self, thread_key: &str) -> Option<&str> {
        self.threads
            .get(thread_key)
            .and_then(|t| t.conversation_id.as_deref())
    }

    #[cfg(test)]
    pub fn active_conversation_id(&self) -> Option<&str> {
        self.thread_conversation_id(&self.active_thread)
            .or(self.conversation_id.as_deref())
    }
}

/// Validates and normalizes a user-supplied thread name.
/// Allows letters, digits, `-`, and `_`; collapses whitespace into `-`.
pub fn normalize_thread_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().to_lowercase();
    if trimmed.is_empty() {
        return Err("Thread name cannot be empty".to_string());
    }
    if trimmed.starts_with(TOPIC_THREAD_PREFIX) {
        return Err("Thread name cannot start with reserved prefix 'topic:'".to_string());
    }

    let mut out = String::new();
    let mut prev_sep = false;
    for ch in trimmed.chars() {
        if ch.is_alphanumeric() {
            out.push(ch);
            prev_sep = false;
        } else if ch == '-' || ch == '_' || ch.is_whitespace() {
            let sep = if ch == '_' { '_' } else { '-' };
            if !out.is_empty() && !prev_sep {
                out.push(sep);
                prev_sep = true;
            }
        }
    }

    let cleaned = out.trim_matches(|c| c == '-' || c == '_').to_string();
    if cleaned.is_empty() {
        return Err("Thread name must contain at least one letter or digit".to_string());
    }

    let mut capped = String::new();
    for (char_count, ch) in cleaned.chars().enumerate() {
        if char_count >= MAX_THREAD_NAME_CHARS
            || capped.len() + ch.len_utf8() > MAX_THREAD_NAME_BYTES
        {
            break;
        }
        capped.push(ch);
    }
    let capped = capped.trim_matches(|c| c == '-' || c == '_').to_string();
    if capped.is_empty() {
        return Err("Thread name must contain at least one letter or digit".to_string());
    }

    Ok(capped)
}

pub fn topic_thread_key(topic_id: i64) -> String {
    format!("{}{}", TOPIC_THREAD_PREFIX, topic_id)
}

pub fn is_topic_thread_key(key: &str) -> bool {
    key.starts_with(TOPIC_THREAD_PREFIX)
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct StateFile {
    #[serde(default)]
    chats: HashMap<i64, ChatSession>,
}

pub struct BotStateStore {
    path: PathBuf,
    inner: Mutex<StateFile>,
}

impl BotStateStore {
    pub fn load(path: PathBuf) -> Self {
        let mut state = std::fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<StateFile>(&raw).ok())
            .unwrap_or_default();
        for chat in state.chats.values_mut() {
            chat.normalize_legacy();
        }
        Self {
            path,
            inner: Mutex::new(state),
        }
    }

    fn save_locked(&self, state: &StateFile) -> Result<(), String> {
        let json = serde_json::to_string_pretty(state)
            .map_err(|e| format!("Failed to serialize state: {}", e))?;
        crate::config::write_private_atomic(&self.path, json.as_bytes())
    }

    pub fn get_session(&self, chat_id: i64) -> ChatSession {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.chats.get(&chat_id).cloned().unwrap_or_default()
    }

    pub fn get_active_thread(&self, chat_id: i64) -> String {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .chats
            .get(&chat_id)
            .map(|c| c.active_thread.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(default_thread_name)
    }

    /// Resolves the effective thread key for a chat message.
    /// Telegram forum topics (`message_thread_id`) always map to an isolated `topic:<id>` key;
    /// regular messages use the chat's active named thread.
    pub fn resolve_thread_key(&self, chat_id: i64, topic_id: Option<i64>) -> String {
        match topic_id {
            Some(tid) if tid > 0 => topic_thread_key(tid),
            _ => self.get_active_thread(chat_id),
        }
    }

    #[cfg(test)]
    pub fn get_thread_conversation_id(&self, chat_id: i64, thread_key: &str) -> Option<String> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .chats
            .get(&chat_id)
            .and_then(|c| c.thread_conversation_id(thread_key).map(str::to_string))
    }

    pub fn set_thread_conversation_id(
        &self,
        chat_id: i64,
        thread_key: &str,
        conv_id: String,
        increment_turns: bool,
    ) -> Result<(), String> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let chat = guard.chats.entry(chat_id).or_default();
        let thread = chat.threads.entry(thread_key.to_string()).or_default();
        thread.conversation_id = Some(conv_id);
        if increment_turns {
            thread.turns = thread.turns.saturating_add(1);
        }
        thread.updated_at = Some(Utc::now().timestamp());
        self.save_locked(&guard)
    }

    pub fn clear_thread_conversation(
        &self,
        chat_id: i64,
        thread_key: &str,
    ) -> Result<Option<String>, String> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let chat = guard.chats.entry(chat_id).or_default();
        let prev = if let Some(thread) = chat.threads.get_mut(thread_key) {
            thread.turns = 0;
            thread.updated_at = Some(Utc::now().timestamp());
            thread.conversation_id.take()
        } else {
            None
        };
        self.save_locked(&guard)?;
        Ok(prev)
    }

    /// Switches the chat's active named thread to `raw_name`, creating it if absent.
    /// Returns `(normalized_name, created_new)`.
    pub fn switch_or_create_thread(
        &self,
        chat_id: i64,
        raw_name: &str,
    ) -> Result<(String, bool), String> {
        let name = normalize_thread_name(raw_name)?;
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let chat = guard.chats.entry(chat_id).or_default();
        let created = name != DEFAULT_THREAD && !chat.threads.contains_key(&name);
        chat.threads.entry(name.clone()).or_default();
        chat.active_thread = name.clone();
        self.save_locked(&guard)?;
        Ok((name, created))
    }

    /// Deletes a named thread. Deleting `main` resets its conversation instead of removing it.
    /// If the deleted thread was active, switches active thread back to `main`.
    pub fn delete_thread(&self, chat_id: i64, raw_name: &str) -> Result<bool, String> {
        let name = normalize_thread_name(raw_name)?;
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let chat = guard.chats.entry(chat_id).or_default();
        if name == DEFAULT_THREAD {
            let had = chat
                .threads
                .get_mut(DEFAULT_THREAD)
                .map(|t| {
                    let existed = t.conversation_id.is_some() || t.turns > 0;
                    t.conversation_id = None;
                    t.turns = 0;
                    t.updated_at = Some(Utc::now().timestamp());
                    existed
                })
                .unwrap_or(false);
            self.save_locked(&guard)?;
            return Ok(had);
        }

        let removed = chat.threads.remove(&name).is_some();
        if chat.active_thread == name {
            chat.active_thread = default_thread_name();
        }
        self.save_locked(&guard)?;
        Ok(removed)
    }

    /// Lists named threads for a chat (excluding `topic:*` forum keys).
    /// Always includes `main` first, followed by other named threads sorted alphabetically.
    pub fn list_named_threads(&self, chat_id: i64) -> Vec<ThreadSummary> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let chat = guard.chats.get(&chat_id);
        let active = chat
            .map(|c| c.active_thread.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_THREAD);

        let mut list = Vec::new();
        let main_state = chat
            .and_then(|c| c.threads.get(DEFAULT_THREAD))
            .cloned()
            .unwrap_or_default();
        list.push(ThreadSummary {
            name: DEFAULT_THREAD.to_string(),
            conversation_id: main_state.conversation_id,
            turns: main_state.turns,
            updated_at: main_state.updated_at,
            active: active == DEFAULT_THREAD,
        });

        if let Some(c) = chat {
            for (name, st) in &c.threads {
                if name == DEFAULT_THREAD || is_topic_thread_key(name) {
                    continue;
                }
                list.push(ThreadSummary {
                    name: name.clone(),
                    conversation_id: st.conversation_id.clone(),
                    turns: st.turns,
                    updated_at: st.updated_at,
                    active: active == name.as_str(),
                });
            }
        }

        list
    }

    #[allow(dead_code)]
    pub fn set_conversation_id(&self, chat_id: i64, conv_id: String) -> Result<(), String> {
        let key = self.get_active_thread(chat_id);
        self.set_thread_conversation_id(chat_id, &key, conv_id, true)
    }

    #[allow(dead_code)]
    pub fn clear_conversation(&self, chat_id: i64) -> Result<Option<String>, String> {
        let key = self.get_active_thread(chat_id);
        self.clear_thread_conversation(chat_id, &key)
    }

    pub fn set_model(&self, chat_id: i64, model: Option<String>) -> Result<(), String> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.chats.entry(chat_id).or_default().model = model;
        self.save_locked(&guard)
    }

    pub fn set_effort(&self, chat_id: i64, effort: Option<String>) -> Result<(), String> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.chats.entry(chat_id).or_default().effort = effort;
        self.save_locked(&guard)
    }

    pub fn set_engine(&self, chat_id: i64, engine: ChatEngine) -> Result<(), String> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.chats.entry(chat_id).or_default().engine = engine;
        self.save_locked(&guard)
    }

    pub fn get_lang(&self, chat_id: i64, default_lang: BotLang) -> BotLang {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .chats
            .get(&chat_id)
            .and_then(|c| c.lang)
            .unwrap_or(default_lang)
    }

    pub fn set_lang(&self, chat_id: i64, lang: BotLang) -> Result<(), String> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.chats.entry(chat_id).or_default().lang = Some(lang);
        self.save_locked(&guard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_persists_conversations_and_resets_on_new() {
        let dir = std::env::temp_dir().join(format!("vb_state_{}", uuid::Uuid::new_v4()));
        let path = dir.join("state.json");

        let store = BotStateStore::load(path.clone());
        assert_eq!(store.get_session(42).active_conversation_id(), None);

        store
            .set_conversation_id(42, "conv-12345678".to_string())
            .unwrap();
        store
            .set_model(42, Some("gemini-3-pro".to_string()))
            .unwrap();
        store.set_effort(42, Some("high".to_string())).unwrap();

        // Reload from disk to verify persistence
        let reloaded = BotStateStore::load(path.clone());
        let sess = reloaded.get_session(42);
        assert_eq!(sess.active_conversation_id(), Some("conv-12345678"));
        assert_eq!(sess.model.as_deref(), Some("gemini-3-pro"));
        assert_eq!(sess.effort.as_deref(), Some("high"));

        // Clear conversation (/new) keeps model & effort
        let prev = reloaded.clear_conversation(42).unwrap();
        assert_eq!(prev.as_deref(), Some("conv-12345678"));
        let after = reloaded.get_session(42);
        assert_eq!(after.active_conversation_id(), None);
        assert_eq!(after.model.as_deref(), Some("gemini-3-pro"));
        assert_eq!(after.effort.as_deref(), Some("high"));

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn migrates_legacy_state_json_into_main_thread() {
        let dir = std::env::temp_dir().join(format!("vb_legacy_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");

        let legacy_json = serde_json::json!({
            "chats": {
                "77": {
                    "conversation_id": "legacy-conv-99",
                    "model": "gemini-3-pro",
                    "effort": "medium"
                }
            }
        });
        std::fs::write(&path, serde_json::to_string_pretty(&legacy_json).unwrap()).unwrap();

        let store = BotStateStore::load(path.clone());
        assert_eq!(store.get_active_thread(77), "main");
        assert_eq!(
            store.get_thread_conversation_id(77, "main").as_deref(),
            Some("legacy-conv-99")
        );
        let sess = store.get_session(77);
        assert_eq!(sess.conversation_id, None);
        assert_eq!(sess.active_conversation_id(), Some("legacy-conv-99"));

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn named_threads_isolate_conversations_and_support_switch_and_delete() {
        let dir = std::env::temp_dir().join(format!("vb_threads_{}", uuid::Uuid::new_v4()));
        let path = dir.join("state.json");
        let store = BotStateStore::load(path.clone());

        store
            .set_thread_conversation_id(10, "main", "conv-main".to_string(), true)
            .unwrap();

        let (name, created) = store.switch_or_create_thread(10, "Dev Work!").unwrap();
        assert_eq!(name, "dev-work");
        assert!(created);
        assert_eq!(store.get_active_thread(10), "dev-work");
        assert_eq!(store.get_thread_conversation_id(10, "dev-work"), None);

        store
            .set_thread_conversation_id(10, "dev-work", "conv-dev".to_string(), true)
            .unwrap();
        store
            .set_thread_conversation_id(10, "dev-work", "conv-dev".to_string(), true)
            .unwrap();

        // Main thread is untouched
        assert_eq!(
            store.get_thread_conversation_id(10, "main").as_deref(),
            Some("conv-main")
        );

        // Switching to existing thread reports created=false
        let (same, created_again) = store.switch_or_create_thread(10, "dev-work").unwrap();
        assert_eq!(same, "dev-work");
        assert!(!created_again);

        let list = store.list_named_threads(10);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "main");
        assert!(!list[0].active);
        assert_eq!(list[0].turns, 1);
        assert_eq!(list[1].name, "dev-work");
        assert!(list[1].active);
        assert_eq!(list[1].turns, 2);

        // Deleting active thread falls back to main
        assert!(store.delete_thread(10, "dev-work").unwrap());
        assert_eq!(store.get_active_thread(10), "main");
        assert_eq!(store.list_named_threads(10).len(), 1);

        // Deleting main resets it instead of removing it
        assert!(store.delete_thread(10, "main").unwrap());
        assert_eq!(store.get_thread_conversation_id(10, "main"), None);
        assert_eq!(store.list_named_threads(10).len(), 1);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn forum_topics_use_isolated_keys_and_are_hidden_from_named_list() {
        let dir = std::env::temp_dir().join(format!("vb_topics_{}", uuid::Uuid::new_v4()));
        let path = dir.join("state.json");
        let store = BotStateStore::load(path.clone());

        assert_eq!(store.resolve_thread_key(5, None), "main");
        assert_eq!(store.resolve_thread_key(5, Some(1234)), "topic:1234");

        store
            .set_thread_conversation_id(5, "topic:1234", "conv-topic-1234".to_string(), true)
            .unwrap();
        store
            .set_thread_conversation_id(5, "main", "conv-main".to_string(), true)
            .unwrap();

        assert_eq!(
            store.get_thread_conversation_id(5, "topic:1234").as_deref(),
            Some("conv-topic-1234")
        );
        assert_eq!(
            store.get_thread_conversation_id(5, "main").as_deref(),
            Some("conv-main")
        );

        let named = store.list_named_threads(5);
        assert_eq!(named.len(), 1);
        assert_eq!(named[0].name, "main");

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn normalize_thread_name_handles_valid_and_invalid_inputs() {
        assert_eq!(
            normalize_thread_name("  Dev_Backend  ").unwrap(),
            "dev_backend"
        );
        assert_eq!(
            normalize_thread_name("My  Cool--Project!").unwrap(),
            "my-cool-project"
        );
        assert_eq!(normalize_thread_name("Работа 1").unwrap(), "работа-1");
        assert!(normalize_thread_name("").is_err());
        assert!(normalize_thread_name("   ---   ").is_err());
        assert!(normalize_thread_name("topic:42").is_err());

        let long = "a".repeat(50);
        let norm = normalize_thread_name(&long).unwrap();
        assert_eq!(norm.chars().count(), MAX_THREAD_NAME_CHARS);
    }

    #[test]
    fn chat_engine_parses_toggles_and_persists() {
        assert_eq!(ChatEngine::parse("agy"), Some(ChatEngine::Agy));
        assert_eq!(ChatEngine::parse("AGENT"), Some(ChatEngine::Agy));
        assert_eq!(ChatEngine::parse("groq"), Some(ChatEngine::Groq));
        assert_eq!(ChatEngine::parse("fast"), Some(ChatEngine::Groq));
        assert_eq!(ChatEngine::parse("unknown"), None);
        assert_eq!(ChatEngine::Agy.toggle(), ChatEngine::Groq);
        assert_eq!(ChatEngine::Groq.toggle(), ChatEngine::Agy);

        let dir = std::env::temp_dir().join(format!("vb_engine_{}", uuid::Uuid::new_v4()));
        let path = dir.join("state.json");
        let store = BotStateStore::load(path.clone());
        assert_eq!(store.get_session(99).engine, ChatEngine::Agy);

        store.set_engine(99, ChatEngine::Groq).unwrap();
        let reloaded = BotStateStore::load(path);
        assert_eq!(reloaded.get_session(99).engine, ChatEngine::Groq);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn chat_lang_falls_back_to_default_and_persists() {
        let dir = std::env::temp_dir().join(format!("vb_lang_{}", uuid::Uuid::new_v4()));
        let path = dir.join("state.json");
        let store = BotStateStore::load(path.clone());

        assert_eq!(store.get_lang(77, BotLang::En), BotLang::En);
        assert_eq!(store.get_lang(77, BotLang::Ru), BotLang::Ru);

        store.set_lang(77, BotLang::Ru).unwrap();
        let reloaded = BotStateStore::load(path);
        assert_eq!(reloaded.get_lang(77, BotLang::En), BotLang::Ru);

        let _ = std::fs::remove_dir_all(dir);
    }
}
