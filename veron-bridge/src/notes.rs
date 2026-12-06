use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum NoteSource {
    #[default]
    Text,
    Voice,
}

impl NoteSource {
    pub fn as_str(self) -> &'static str {
        match self {
            NoteSource::Text => "text",
            NoteSource::Voice => "voice",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Note {
    pub id: u64,
    pub date: String,
    pub time: String,
    #[serde(default)]
    pub source: NoteSource,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<DateTime<Utc>>,
}

pub struct NotesStore {
    path: PathBuf,
}

impl NotesStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn list(&self) -> Vec<Note> {
        let Ok(raw) = std::fs::read_to_string(&self.path) else {
            return Vec::new();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn count(&self) -> usize {
        self.list().len()
    }

    #[allow(dead_code)]
    pub fn get(&self, id: u64) -> Option<Note> {
        self.list().into_iter().find(|n| n.id == id)
    }

    fn save(&self, items: &[Note]) -> Result<(), String> {
        let json = serde_json::to_string_pretty(items)
            .map_err(|e| format!("Failed to serialize notes: {}", e))?;
        crate::config::write_private_atomic(&self.path, json.as_bytes())
    }

    pub fn add(&self, text: &str, source: NoteSource) -> Result<Note, String> {
        let clean = text.trim();
        if clean.is_empty() {
            return Err("Note text cannot be empty".to_string());
        }

        let mut items = self.list();
        let next_id = items.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        let now_local = Local::now();
        let note = Note {
            id: next_id,
            date: now_local.format("%Y-%m-%d").to_string(),
            time: now_local.format("%H:%M").to_string(),
            source,
            text: clean.to_string(),
            created_at: Some(Utc::now()),
        };
        items.insert(0, note.clone());
        self.save(&items)?;
        Ok(note)
    }

    pub fn delete(&self, id: u64) -> Result<bool, String> {
        let items = self.list();
        let before = items.len();
        let kept: Vec<Note> = items.into_iter().filter(|n| n.id != id).collect();
        if kept.len() == before {
            return Ok(false);
        }
        self.save(&kept)?;
        Ok(true)
    }

    /// Case-insensitive multi-term search across text, date, source, and `#id`.
    /// Empty queries return all notes.
    pub fn search(&self, query: &str) -> Vec<Note> {
        let items = self.list();
        filter_notes(&items, query)
    }
}

/// Filter a slice of notes by whitespace-separated case-insensitive terms.
pub fn filter_notes(items: &[Note], query: &str) -> Vec<Note> {
    let terms: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    if terms.is_empty() {
        return items.to_vec();
    }

    items
        .iter()
        .filter(|note| {
            let text_low = note.text.to_lowercase();
            let id_hash = format!("#{}", note.id);
            let id_plain = note.id.to_string();
            let source_low = note.source.as_str();
            terms.iter().all(|term| {
                text_low.contains(term)
                    || note.date.contains(term)
                    || source_low == term
                    || id_hash == *term
                    || id_plain == *term
            })
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store() -> (PathBuf, NotesStore) {
        let dir = std::env::temp_dir().join(format!("vb_notes_{}", uuid::Uuid::new_v4()));
        let store = NotesStore::new(dir.join("notes.json"));
        (dir, store)
    }

    #[test]
    fn add_list_get_and_delete_notes() {
        let (dir, store) = temp_store();
        assert_eq!(store.count(), 0);

        let n1 = store.add("First idea", NoteSource::Text).unwrap();
        let n2 = store
            .add("  Voice memo about Rust  ", NoteSource::Voice)
            .unwrap();

        assert_eq!(n1.id, 1);
        assert_eq!(n2.id, 2);
        assert_eq!(n2.source, NoteSource::Voice);
        assert_eq!(n2.text, "Voice memo about Rust");

        // Newest first
        let all = store.list();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, 2);
        assert_eq!(all[1].id, 1);
        assert_eq!(store.get(1).unwrap().text, "First idea");
        assert!(store.get(99).is_none());

        assert!(store.delete(1).unwrap());
        assert!(!store.delete(1).unwrap());
        assert_eq!(store.count(), 1);

        // Next ID stays monotonic above remaining max
        let n3 = store.add("Third note", NoteSource::Text).unwrap();
        assert_eq!(n3.id, 3);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn rejects_empty_or_whitespace_note() {
        let (dir, store) = temp_store();
        assert!(store.add("", NoteSource::Text).is_err());
        assert!(store.add("   \n\t  ", NoteSource::Voice).is_err());
        assert_eq!(store.count(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn search_matches_case_insensitively_across_fields_and_unicode() {
        let (dir, store) = temp_store();
        store.add("Купить молоко и хлеб", NoteSource::Text).unwrap();
        store
            .add("Deploy Veron bridge to VPS", NoteSource::Voice)
            .unwrap();
        store
            .add("Review tokio timeout logic", NoteSource::Text)
            .unwrap();

        // Unicode case-insensitive match
        let ru = store.search("МОЛОКО");
        assert_eq!(ru.len(), 1);
        assert_eq!(ru[0].id, 1);

        // Multi-term AND search + source match
        let voice = store.search("voice vps");
        assert_eq!(voice.len(), 1);
        assert_eq!(voice[0].id, 2);

        // ID search
        let by_id = store.search("#3");
        assert_eq!(by_id.len(), 1);
        assert_eq!(by_id[0].id, 3);

        // Empty query returns all
        assert_eq!(store.search("   ").len(), 3);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn loads_legacy_alt_bridge_json_schema() {
        let (dir, store) = temp_store();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("notes.json"),
            r#"[
              {"id": 7, "date": "2026-11-30", "time": "21:15", "source": "voice", "text": "Legacy voice note"},
              {"id": 3, "date": "2026-11-29", "time": "09:00", "text": "Legacy without source"}
            ]"#,
        )
        .unwrap();

        let notes = store.list();
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0].id, 7);
        assert_eq!(notes[0].source, NoteSource::Voice);
        assert_eq!(notes[1].id, 3);
        assert_eq!(notes[1].source, NoteSource::Text);
        assert!(notes[1].created_at.is_none());

        let _ = std::fs::remove_dir_all(dir);
    }
}
