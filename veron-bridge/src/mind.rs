use chrono::Local;
use clap::Subcommand;
use serde::Serialize;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const DEFAULT_MAX_MAIN_CHARS: usize = 3500;
pub const DEFAULT_MAX_EPISODE_CHARS: usize = 2000;
pub const DEFAULT_MAX_EPISODES: usize = 2;

pub const DEFAULT_MEMORY_TEMPLATE: &str = "\
# Long-Term Memory

## Profile & Preferences
- (Add durable facts about tastes, tools, workflows, and preferences here.)

## Active Commitments & Follow-ups
- (Add habits, goals, pending tasks, and things to check in on here.)

## Notes
- Keep entries concise, dated (YYYY-MM-DD), and deduplicated.
";

#[derive(Debug, Clone)]
pub struct MindStore {
    root: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
pub struct MindStatus {
    pub root: PathBuf,
    pub memory_file: PathBuf,
    pub memory_exists: bool,
    pub memory_bytes: u64,
    pub memory_lines: usize,
    pub episodes_dir: PathBuf,
    pub episode_count: usize,
    pub recent_episodes: Vec<String>,
}

impl MindStatus {
    pub fn format_human(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("Mind directory : {}\n", self.root.display()));
        if self.memory_exists {
            out.push_str(&format!(
                "MEMORY.md      : {} ({} bytes, {} lines)\n",
                self.memory_file.display(),
                self.memory_bytes,
                self.memory_lines
            ));
        } else {
            out.push_str(&format!(
                "MEMORY.md      : {} (not initialized)\n",
                self.memory_file.display()
            ));
        }
        out.push_str(&format!(
            "Episodes       : {} file(s) in {}\n",
            self.episode_count,
            self.episodes_dir.display()
        ));
        if self.recent_episodes.is_empty() {
            out.push_str("Recent episodes: (none)\n");
        } else {
            out.push_str(&format!(
                "Recent episodes: {}\n",
                self.recent_episodes.join(", ")
            ));
        }
        out
    }
}

#[derive(Debug, Subcommand)]
pub enum MindCommand {
    /// Show memory store status (path, MEMORY.md size, recent episodes)
    Status,
    /// Print assembled cross-session memory context
    Context {
        #[arg(long, default_value_t = DEFAULT_MAX_MAIN_CHARS)]
        max_main: usize,
        #[arg(long, default_value_t = DEFAULT_MAX_EPISODE_CHARS)]
        max_episode: usize,
        #[arg(long, default_value_t = DEFAULT_MAX_EPISODES)]
        max_episodes: usize,
    },
    /// Append a timestamped bullet note to today's episode file
    Log {
        #[arg(required = true)]
        note: Vec<String>,
    },
    /// Print resolved mind directory path
    Path,
}

pub fn run_mind_command(cmd: MindCommand, store: &MindStore) -> Result<i32, String> {
    match cmd {
        MindCommand::Status => {
            let st = store.status();
            print!("{}", st.format_human());
            Ok(0)
        }
        MindCommand::Context {
            max_main,
            max_episode,
            max_episodes,
        } => {
            let ctx = store
                .try_build_context(max_main, max_episode, max_episodes)
                .map_err(|e| format!("Failed to build memory context: {}", e))?;
            if !ctx.is_empty() {
                println!("{}", ctx);
            }
            Ok(0)
        }
        MindCommand::Log { note } => {
            let joined = note.join(" ");
            let path = store
                .append_episode(&joined)
                .map_err(|e| format!("Failed to append episode note: {}", e))?;
            println!("{}", path.display());
            Ok(0)
        }
        MindCommand::Path => {
            println!("{}", store.root().display());
            Ok(0)
        }
    }
}

/// Tail-clips `text` to at most `max_chars` Unicode scalar values, preserving valid UTF-8
/// boundaries and prepending `...[truncated]\n` when truncated.
pub fn clip_tail(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return text.to_string();
    }
    let total = text.chars().count();
    if total <= max_chars {
        return text.to_string();
    }
    let skip = total - max_chars;
    let byte_idx = text
        .char_indices()
        .nth(skip)
        .map(|(idx, _)| idx)
        .unwrap_or(text.len());
    format!("...[truncated]\n{}", &text[byte_idx..])
}

#[cfg(unix)]
fn set_dir_mode_0700(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn set_dir_mode_0700(_path: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn set_file_mode_0600(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn set_file_mode_0600(_path: &Path) -> io::Result<()> {
    Ok(())
}

impl MindStore {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn memory_file(&self) -> PathBuf {
        self.root.join("MEMORY.md")
    }

    pub fn episodes_dir(&self) -> PathBuf {
        self.root.join("episodes")
    }

    pub fn episode_file_for_date(&self, date: &str) -> PathBuf {
        self.episodes_dir().join(format!("{}.md", date))
    }

    pub fn today_episode_file(&self) -> PathBuf {
        let today = Local::now().format("%Y-%m-%d").to_string();
        self.episode_file_for_date(&today)
    }

    /// Creates `root` and `episodes/` with `0700` permissions (Unix) and writes
    /// `DEFAULT_MEMORY_TEMPLATE` to `MEMORY.md` (`0600`) only if it does not exist.
    pub fn ensure_files(&self) -> io::Result<()> {
        fs::create_dir_all(&self.root)?;
        set_dir_mode_0700(&self.root)?;

        let ep_dir = self.episodes_dir();
        fs::create_dir_all(&ep_dir)?;
        set_dir_mode_0700(&ep_dir)?;

        let mem_file = self.memory_file();
        if !mem_file.exists() {
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            match opts.open(&mem_file) {
                Ok(mut f) => {
                    f.write_all(DEFAULT_MEMORY_TEMPLATE.as_bytes())?;
                    f.flush()?;
                    set_file_mode_0600(&mem_file)?;
                }
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
                Err(err) => return Err(err),
            }
        }
        Ok(())
    }

    /// Reads `MEMORY.md` and up to `max_episodes` newest `*.md` files from `episodes/`,
    /// returning formatted markdown sections for prompt injection.
    pub fn try_build_context(
        &self,
        max_main_chars: usize,
        max_episode_chars: usize,
        max_episodes: usize,
    ) -> io::Result<String> {
        self.ensure_files()?;
        let mut parts: Vec<String> = Vec::new();

        let mem_file = self.memory_file();
        if mem_file.is_file() {
            let main_raw = fs::read_to_string(&mem_file)?;
            let main_text = main_raw.trim();
            if !main_text.is_empty() {
                parts.push(format!(
                    "### MEMORY.md ({})\n{}",
                    mem_file.display(),
                    clip_tail(main_text, max_main_chars)
                ));
            }
        }

        if max_episodes > 0 {
            let ep_files = self.sorted_episode_files()?;
            for ep in ep_files.into_iter().take(max_episodes) {
                let ep_raw = fs::read_to_string(&ep)?;
                let ep_text = ep_raw.trim();
                if !ep_text.is_empty() {
                    let stem = ep
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("episode");
                    parts.push(format!(
                        "### Episode {} ({})\n{}",
                        stem,
                        ep.display(),
                        clip_tail(ep_text, max_episode_chars)
                    ));
                }
            }
        }

        Ok(parts.join("\n\n"))
    }

    /// Non-fatal wrapper around `try_build_context` that logs a warning and returns an
    /// empty string if disk I/O fails.
    pub fn build_context(
        &self,
        max_main_chars: usize,
        max_episode_chars: usize,
        max_episodes: usize,
    ) -> String {
        match self.try_build_context(max_main_chars, max_episode_chars, max_episodes) {
            Ok(ctx) => ctx,
            Err(err) => {
                tracing::warn!(
                    "Failed to build veron-mind context from {}: {}",
                    self.root.display(),
                    err
                );
                String::new()
            }
        }
    }

    /// Returns concise instructions telling `agy` where `MEMORY.md` and today's episode
    /// file live and how to maintain them.
    pub fn instructions(&self) -> String {
        let mem_file = self.memory_file();
        let today_ep = self.today_episode_file();
        format!(
            "Long-term cross-session memory:\n\
            - Durable memory file: `{}`\n\
            - Daily episode log: `{}`\n\
            - Whenever the user shares important personal context, preferences, decisions, \
            active commitments/habits, or asks to remember/track something, update `MEMORY.md` \
            (concise dated bullets in `YYYY-MM-DD` format, deduplicated) and/or append a short note to today's episode file.\n\
            - Use this memory naturally: keep track of active commitments and follow up when relevant.",
            mem_file.display(),
            today_ep.display()
        )
    }

    /// Appends a timestamped bullet (`- [HH:MM] <text>`) to today's episode file,
    /// creating the file with `# Episode YYYY-MM-DD` header if new.
    pub fn append_episode(&self, text: &str) -> io::Result<PathBuf> {
        let now = Local::now();
        let date = now.format("%Y-%m-%d").to_string();
        let time_hhmm = now.format("%H:%M").to_string();
        self.append_episode_at(&date, &time_hhmm, text)
    }

    fn append_episode_at(&self, date: &str, time_hhmm: &str, text: &str) -> io::Result<PathBuf> {
        let cleaned = text
            .replace("\r\n", "\n")
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if cleaned.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "episode note cannot be empty",
            ));
        }

        self.ensure_files()?;
        let path = self.episode_file_for_date(date);
        let existing_len = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let needs_leading_newline = if existing_len > 0 {
            fs::read(&path)
                .map(|bytes| !bytes.ends_with(b"\n"))
                .unwrap_or(false)
        } else {
            false
        };

        let mut opts = OpenOptions::new();
        opts.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&path)?;
        if existing_len == 0 {
            writeln!(file, "# Episode {}\n", date)?;
        } else if needs_leading_newline {
            writeln!(file)?;
        }
        writeln!(file, "- [{}] {}", time_hhmm, cleaned)?;
        file.flush()?;
        set_file_mode_0600(&path)?;
        Ok(path)
    }

    /// Reports root path, `MEMORY.md` byte size & line count, total episode files,
    /// and latest 5 episode dates.
    pub fn status(&self) -> MindStatus {
        let mem_file = self.memory_file();
        let (memory_exists, memory_bytes, memory_lines) = if mem_file.is_file() {
            let bytes = fs::metadata(&mem_file).map(|m| m.len()).unwrap_or(0);
            let lines = fs::read_to_string(&mem_file)
                .map(|s| s.lines().count())
                .unwrap_or(0);
            (true, bytes, lines)
        } else {
            (false, 0, 0)
        };

        let episodes = self.sorted_episode_files().unwrap_or_default();
        let episode_count = episodes.len();
        let recent_episodes = episodes
            .into_iter()
            .take(5)
            .filter_map(|p| p.file_stem().and_then(|s| s.to_str()).map(String::from))
            .collect();

        MindStatus {
            root: self.root.clone(),
            memory_file: mem_file,
            memory_exists,
            memory_bytes,
            memory_lines,
            episodes_dir: self.episodes_dir(),
            episode_count,
            recent_episodes,
        }
    }

    fn sorted_episode_files(&self) -> io::Result<Vec<PathBuf>> {
        let ep_dir = self.episodes_dir();
        if !ep_dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut files: Vec<PathBuf> = fs::read_dir(&ep_dir)?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
            })
            .collect();
        files.sort_by(|a, b| {
            let name_a = a.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let name_b = b.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name_b.cmp(name_a)
        });
        Ok(files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_mind_dir(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("vb_mind_{}_{}", tag, uuid::Uuid::new_v4()))
    }

    #[test]
    fn ensure_files_creates_structure_and_does_not_overwrite() {
        let dir = temp_mind_dir("ensure");
        let store = MindStore::new(dir.clone());

        store.ensure_files().unwrap();
        assert!(store.root().is_dir());
        assert!(store.episodes_dir().is_dir());
        assert!(store.memory_file().is_file());
        assert_eq!(
            fs::read_to_string(store.memory_file()).unwrap(),
            DEFAULT_MEMORY_TEMPLATE
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let root_mode = fs::metadata(store.root()).unwrap().permissions().mode() & 0o777;
            let ep_mode = fs::metadata(store.episodes_dir())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            let mem_mode = fs::metadata(store.memory_file())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(root_mode, 0o700);
            assert_eq!(ep_mode, 0o700);
            assert_eq!(mem_mode, 0o600);
        }

        // Write custom content and ensure a second call does not overwrite it.
        let custom = "# Custom Memory\n- 2026-01-01 Keep this.\n";
        fs::write(store.memory_file(), custom).unwrap();
        store.ensure_files().unwrap();
        assert_eq!(fs::read_to_string(store.memory_file()).unwrap(), custom);

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn clip_tail_is_utf8_safe_with_cyrillic_and_emoji() {
        let sample = "Привет мир! 🚀🔥✨ Тестовая строка с эмодзи 🧠🎯 и кириллицей";
        // Clip across every possible char boundary from 1..=len+2
        let total = sample.chars().count();
        for limit in 1..=(total + 2) {
            let clipped = clip_tail(sample, limit);
            if limit >= total {
                assert_eq!(clipped, sample);
            } else {
                assert!(clipped.starts_with("...[truncated]\n"));
                let tail = clipped.strip_prefix("...[truncated]\n").unwrap();
                assert_eq!(tail.chars().count(), limit);
                assert!(sample.ends_with(tail));
            }
        }
        // Zero limit disables clipping
        assert_eq!(clip_tail(sample, 0), sample);
    }

    #[test]
    fn build_context_sorts_episodes_newest_first_and_respects_limit() {
        let dir = temp_mind_dir("episodes");
        let store = MindStore::new(dir.clone());
        store.ensure_files().unwrap();

        fs::write(store.memory_file(), "# Memory\n- Prefers concise answers").unwrap();
        fs::write(
            store.episode_file_for_date("2026-03-01"),
            "# Episode 2026-03-01\n- [10:00] Oldest",
        )
        .unwrap();
        fs::write(
            store.episode_file_for_date("2026-03-03"),
            "# Episode 2026-03-03\n- [12:00] Newest",
        )
        .unwrap();
        fs::write(
            store.episode_file_for_date("2026-03-02"),
            "# Episode 2026-03-02\n- [11:00] Middle",
        )
        .unwrap();
        // Non-.md files should be ignored
        fs::write(store.episodes_dir().join("2026-03-04.txt"), "ignore me").unwrap();

        let ctx = store.build_context(3500, 2000, 2);
        assert!(ctx.contains("### MEMORY.md ("));
        assert!(ctx.contains("Prefers concise answers"));

        let pos_03 = ctx.find("### Episode 2026-03-03").unwrap();
        let pos_02 = ctx.find("### Episode 2026-03-02").unwrap();
        assert!(pos_03 < pos_02, "newest episode must come first");
        assert!(!ctx.contains("2026-03-01"), "should respect max_episodes=2");
        assert!(!ctx.contains("ignore me"), "non-md files must be ignored");

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn append_episode_creates_header_and_appends_timestamped_lines() {
        let dir = temp_mind_dir("append");
        let store = MindStore::new(dir.clone());

        let path1 = store
            .append_episode_at("2026-05-10", "09:15", "Started veron-mind port")
            .unwrap();
        let path2 = store
            .append_episode_at("2026-05-10", "14:42", "Verified UTF-8 clipping\nwith tests")
            .unwrap();
        assert_eq!(path1, path2);

        let content = fs::read_to_string(&path1).unwrap();
        assert_eq!(
            content,
            "# Episode 2026-05-10\n\n- [09:15] Started veron-mind port\n- [14:42] Verified UTF-8 clipping with tests\n"
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path1).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        // Empty note is rejected
        assert!(store.append_episode_at("2026-05-10", "15:00", "   ").is_err());

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn status_and_instructions_report_expected_fields() {
        let dir = temp_mind_dir("status");
        let store = MindStore::new(dir.clone());

        // Before initialization
        let st0 = store.status();
        assert!(!st0.memory_exists);
        assert_eq!(st0.episode_count, 0);

        store.ensure_files().unwrap();
        for day in 1..=7 {
            let date = format!("2026-04-{:02}", day);
            store
                .append_episode_at(&date, "12:00", &format!("Note {}", day))
                .unwrap();
        }

        let st = store.status();
        assert!(st.memory_exists);
        assert!(st.memory_bytes > 0);
        assert!(st.memory_lines >= 5);
        assert_eq!(st.episode_count, 7);
        assert_eq!(
            st.recent_episodes,
            vec![
                "2026-04-07",
                "2026-04-06",
                "2026-04-05",
                "2026-04-04",
                "2026-04-03"
            ]
        );
        let human = st.format_human();
        assert!(human.contains("MEMORY.md"));
        assert!(human.contains("7 file(s)"));

        let instr = store.instructions();
        assert!(instr.contains(&store.memory_file().display().to_string()));
        assert!(instr.contains(&store.today_episode_file().display().to_string()));
        assert!(instr.contains("YYYY-MM-DD"));

        let _ = fs::remove_dir_all(dir);
    }
}
