use crate::agy::{
    list_agy_models, run_agy_streaming, AgyModelInfo, AgyProgress, AgyRequest, CancelHandle,
    TokenUsage,
};
use crate::config::BridgeConfig;
use crate::format::{escape_html, extract_inline_buttons, hud_header};
use crate::groq::{ChatMessage, GroqClient, MAX_WHISPER_FILE_BYTES};
use crate::i18n::{self, strings, tr, BotLang};
use crate::media::{
    cleanup_media_dir, compose_agent_prompt, compose_agent_prompt_multi, compose_voice_prompt,
    format_reply_context, infer_extension, sanitize_filename, save_incoming_file, AttachmentKind,
    SavedAttachment,
};
use crate::mind::{
    MindStore, DEFAULT_MAX_EPISODES, DEFAULT_MAX_EPISODE_CHARS, DEFAULT_MAX_MAIN_CHARS,
};
use crate::notes::{Note, NoteSource, NotesStore};
use crate::reminders::{
    compute_snooze_due, extract_reminder_text_from_message, parse_reminder_spec, RemindersStore,
};
use crate::rich::markdown_to_rich_message;
use crate::state::{BotStateStore, ChatEngine};
use crate::telegram::{
    select_best_photo, InlineButton, InlineKeyboard, TelegramClient, TgCallbackQuery, TgMessage,
};
use crate::telemetry::VpsTelemetry;
use crate::ui;
use crate::usage::{format_tokens, parse_token_budget, UsageStore};
use crate::veron_client::VeronClient;
use chrono::{Local, Utc};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, Mutex as AsyncMutex};
use tokio::time::sleep;

type ThreadLockMap = AsyncMutex<HashMap<(i64, String), Arc<AsyncMutex<()>>>>;
type PendingInputMap = AsyncMutex<HashMap<(i64, Option<i64>), (PendingInput, Instant)>>;
type SnoozeCacheMap = AsyncMutex<HashMap<String, (String, Instant)>>;
type GroqHistoryMap = AsyncMutex<HashMap<(i64, String), Vec<ChatMessage>>>;
type QueuedCountsMap = AsyncMutex<HashMap<(i64, String), usize>>;
type MediaGroupMap = AsyncMutex<HashMap<(i64, String), PendingMediaGroup>>;

const MAX_SNOOZE_CACHE_ENTRIES: usize = 128;
const MAX_GROQ_HISTORY_MESSAGES: usize = 16;
const MEDIA_CLEANUP_TICKS: u32 = 360; // 360 * 10s = 1 hour
const MEDIA_GROUP_DEBOUNCE_MS: u64 = 1300;
const DRAFT_THROTTLE_MS: u64 = 120;
const FALLBACK_EDIT_THROTTLE_MS: u64 = 1200;
const DRAFT_KEEPALIVE_SECS: u64 = 20;

const GROQ_FAST_SYSTEM_PROMPT: &str = "You are a concise, helpful fast-chat assistant inside Veron Bridge (Telegram). Reply clearly in the user's language. You do not have access to local files, shell, or the Windows PC in GROQ fast mode — if the user asks for repo edits, terminal commands, or PC actions, briefly remind them to switch to /mode agy.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingInput {
    ThreadName,
    Note,
    Clipboard,
}

struct PendingMediaGroup {
    messages: Vec<TgMessage>,
    revision: u64,
}

struct DaemonContext {
    cfg: BridgeConfig,
    tg: TelegramClient,
    veron: VeronClient,
    groq: GroqClient,
    state: BotStateStore,
    usage: UsageStore,
    reminders: Mutex<RemindersStore>,
    notes: Mutex<NotesStore>,
    mind: MindStore,
    mind_injected_threads: AsyncMutex<HashSet<(i64, String)>>,
    chat_locks: ThreadLockMap,
    active_cancels: AsyncMutex<HashMap<(i64, String), CancelHandle>>,
    draft_cancels: AsyncMutex<HashMap<(i64, i64), CancelHandle>>,
    next_draft_id: AtomicI64,
    pending_input: PendingInputMap,
    snooze_cache: SnoozeCacheMap,
    groq_history: GroqHistoryMap,
    queued_counts: QueuedCountsMap,
    media_groups: MediaGroupMap,
    models_cache: AsyncMutex<Vec<AgyModelInfo>>,
    started_at: Instant,
}

const PENDING_INPUT_TTL_SECS: u64 = 180;

impl DaemonContext {
    async fn thread_lock(&self, chat_id: i64, thread_key: &str) -> Arc<AsyncMutex<()>> {
        let mut map = self.chat_locks.lock().await;
        map.entry((chat_id, thread_key.to_string()))
            .or_insert_with(|| Arc::new(AsyncMutex::new(())))
            .clone()
    }

    async fn cancel_active(&self, chat_id: i64, thread_key: &str) -> bool {
        let map = self.active_cancels.lock().await;
        if let Some(handle) = map.get(&(chat_id, thread_key.to_string())) {
            handle.cancel();
            return true;
        }
        if let Some((_, handle)) = map.iter().find(|((cid, _), _)| *cid == chat_id) {
            handle.cancel();
            return true;
        }
        false
    }

    async fn cancel_all_active(&self) -> usize {
        let map = self.active_cancels.lock().await;
        for handle in map.values() {
            handle.cancel();
        }
        map.len()
    }

    fn alloc_draft_id(&self) -> i64 {
        let id = self.next_draft_id.fetch_add(1, Ordering::Relaxed);
        if id == 0 {
            self.next_draft_id.fetch_add(1, Ordering::Relaxed)
        } else {
            id
        }
    }

    async fn cancel_by_draft(&self, chat_id: i64, draft_id: i64, topic_id: Option<i64>) -> bool {
        {
            let map = self.draft_cancels.lock().await;
            if let Some(handle) = map.get(&(chat_id, draft_id)) {
                handle.cancel();
                return true;
            }
        }
        let thread_key = self.state.resolve_thread_key(chat_id, topic_id);
        self.cancel_active(chat_id, &thread_key).await
    }

    async fn set_pending_input(
        &self,
        chat_id: i64,
        topic_id: Option<i64>,
        kind: Option<PendingInput>,
    ) {
        let mut map = self.pending_input.lock().await;
        match kind {
            Some(k) => {
                map.insert((chat_id, topic_id), (k, Instant::now()));
            }
            None => {
                map.remove(&(chat_id, topic_id));
            }
        }
    }

    async fn take_pending_input(
        &self,
        chat_id: i64,
        topic_id: Option<i64>,
    ) -> Option<PendingInput> {
        let mut map = self.pending_input.lock().await;
        match map.remove(&(chat_id, topic_id)) {
            Some((kind, at)) if at.elapsed() <= Duration::from_secs(PENDING_INPUT_TTL_SECS) => {
                Some(kind)
            }
            _ => None,
        }
    }

    async fn take_pending_input_if(
        &self,
        chat_id: i64,
        topic_id: Option<i64>,
        expected: PendingInput,
    ) -> bool {
        let mut map = self.pending_input.lock().await;
        let matches = matches!(
            map.get(&(chat_id, topic_id)),
            Some((kind, at))
                if *kind == expected && at.elapsed() <= Duration::from_secs(PENDING_INPUT_TTL_SECS)
        );
        if matches {
            map.remove(&(chat_id, topic_id));
            true
        } else {
            false
        }
    }

    fn list_reminders(&self) -> Vec<crate::reminders::Reminder> {
        let guard = self.reminders.lock().unwrap_or_else(|e| e.into_inner());
        guard.list()
    }

    fn list_notes(&self) -> Vec<Note> {
        let guard = self.notes.lock().unwrap_or_else(|e| e.into_inner());
        guard.list()
    }

    fn notes_count(&self) -> usize {
        let guard = self.notes.lock().unwrap_or_else(|e| e.into_inner());
        guard.count()
    }

    async fn collect_telemetry(&self) -> VpsTelemetry {
        let path = self.cfg.agy_workdir.clone();
        tokio::task::spawn_blocking(move || VpsTelemetry::collect(&path))
            .await
            .unwrap_or_default()
    }

    async fn remember_fired_reminder(&self, short_id: String, text: String) {
        let mut cache = self.snooze_cache.lock().await;
        if cache.len() >= MAX_SNOOZE_CACHE_ENTRIES {
            if let Some(oldest_key) = cache
                .iter()
                .min_by_key(|(_, (_, at))| *at)
                .map(|(k, _)| k.clone())
            {
                cache.remove(&oldest_key);
            }
        }
        cache.insert(short_id, (text, Instant::now()));
    }

    async fn take_fired_reminder(&self, short_id: &str) -> Option<String> {
        let mut cache = self.snooze_cache.lock().await;
        cache.remove(short_id).map(|(text, _)| text)
    }

    async fn clear_groq_history(&self, chat_id: i64, thread_key: &str) {
        let mut map = self.groq_history.lock().await;
        map.remove(&(chat_id, thread_key.to_string()));
    }

    async fn groq_history_snapshot(&self, chat_id: i64, thread_key: &str) -> Vec<ChatMessage> {
        let map = self.groq_history.lock().await;
        map.get(&(chat_id, thread_key.to_string()))
            .cloned()
            .unwrap_or_default()
    }

    async fn push_groq_turn(
        &self,
        chat_id: i64,
        thread_key: &str,
        user_msg: String,
        assistant_msg: String,
    ) {
        let mut map = self.groq_history.lock().await;
        let entry = map.entry((chat_id, thread_key.to_string())).or_default();
        entry.push(ChatMessage::user(user_msg));
        entry.push(ChatMessage::assistant(assistant_msg));
        if entry.len() > MAX_GROQ_HISTORY_MESSAGES {
            let excess = entry.len() - MAX_GROQ_HISTORY_MESSAGES;
            entry.drain(0..excess);
        }
    }

    async fn enter_queue(&self, chat_id: i64, thread_key: &str) -> usize {
        let mut map = self.queued_counts.lock().await;
        let count = map.entry((chat_id, thread_key.to_string())).or_insert(0);
        *count = count.saturating_add(1);
        *count
    }

    async fn leave_queue(&self, chat_id: i64, thread_key: &str) {
        let mut map = self.queued_counts.lock().await;
        if let Some(count) = map.get_mut(&(chat_id, thread_key.to_string())) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                map.remove(&(chat_id, thread_key.to_string()));
            }
        }
    }

    fn chat_lang(&self, chat_id: i64) -> BotLang {
        self.state.get_lang(chat_id, self.cfg.bot_lang)
    }

    async fn fetch_models(&self, force_refresh: bool) -> Result<Vec<AgyModelInfo>, String> {
        if !force_refresh {
            let cached = self.models_cache.lock().await;
            if !cached.is_empty() {
                return Ok(cached.clone());
            }
        }
        let Some(ref agy_bin) = self.cfg.agy_bin else {
            return Err("AGY_BIN is not configured".to_string());
        };
        let list = list_agy_models(agy_bin).await?;
        let mut cached = self.models_cache.lock().await;
        *cached = list.clone();
        Ok(list)
    }
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut term = signal(SignalKind::terminate()).ok();
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = async {
                if let Some(ref mut s) = term {
                    s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

pub async fn run_daemon(config: BridgeConfig) -> Result<(), String> {
    let tg = TelegramClient::new(&config.telegram_bot_token)?;
    let veron = VeronClient::new(
        &config.veron_host,
        config.veron_port,
        &config.veron_token,
        config.veron_token_file.clone(),
    )?;
    let groq = GroqClient::new(
        &config.groq_api_key,
        &config.groq_whisper_model,
        config.groq_whisper_language.clone(),
        config.groq_whisper_prompt.clone(),
    )?
    .with_chat_model(&config.groq_chat_model);

    if config.allowed_user_ids.is_empty() {
        tracing::warn!(
            "ALLOWED_USER_IDS is empty — veron-bridge will reject all incoming Telegram messages until at least one numeric user_id is configured."
        );
    }

    let default_cmds = i18n::bot_commands(config.bot_lang, config.telegram_topics_enabled);
    let en_cmds = i18n::bot_commands(BotLang::En, config.telegram_topics_enabled);
    let ru_cmds = i18n::bot_commands(BotLang::Ru, config.telegram_topics_enabled);
    tg.set_my_commands_for_lang(&default_cmds, None).await;
    tg.set_my_commands_for_lang(&en_cmds, Some("en")).await;
    tg.set_my_commands_for_lang(&ru_cmds, Some("ru")).await;
    tg.set_my_settings_topics(
        config.telegram_topics_enabled,
        config.telegram_topics_enabled,
        config.telegram_topics_enabled,
    )
    .await;

    let state = BotStateStore::load(config.state_file());
    let usage = UsageStore::load(config.usage_file());
    let reminders = Mutex::new(RemindersStore::new(config.reminders_file()));
    let notes = Mutex::new(NotesStore::new(config.notes_file()));
    let mind = config.mind_store();
    let seed_draft_id = (Utc::now().timestamp_millis() & 0x3fff_ffff).max(1);
    let ctx = Arc::new(DaemonContext {
        cfg: config,
        tg,
        veron,
        groq,
        state,
        usage,
        reminders,
        notes,
        mind,
        mind_injected_threads: AsyncMutex::new(HashSet::new()),
        chat_locks: AsyncMutex::new(HashMap::new()),
        active_cancels: AsyncMutex::new(HashMap::new()),
        draft_cancels: AsyncMutex::new(HashMap::new()),
        next_draft_id: AtomicI64::new(seed_draft_id),
        pending_input: AsyncMutex::new(HashMap::new()),
        snooze_cache: AsyncMutex::new(HashMap::new()),
        groq_history: AsyncMutex::new(HashMap::new()),
        queued_counts: AsyncMutex::new(HashMap::new()),
        media_groups: AsyncMutex::new(HashMap::new()),
        models_cache: AsyncMutex::new(Vec::new()),
        started_at: Instant::now(),
    });

    // Background zero-token reminders + periodic media cleanup loop
    let rem_ctx = ctx.clone();
    tokio::spawn(async move {
        let mut ticks: u32 = 0;
        loop {
            sleep(Duration::from_secs(10)).await;
            ticks = ticks.wrapping_add(1);
            let due = {
                let guard = rem_ctx.reminders.lock().unwrap_or_else(|e| e.into_inner());
                guard.peek_due(Utc::now())
            };
            let mut delivered_ids: Vec<String> = Vec::new();
            for item in due {
                let short_id: String = item.id.chars().take(12).collect();
                let lang = rem_ctx.chat_lang(item.chat_id);
                let (html, kb) = ui::render_fired_reminder(lang, &item);
                match rem_ctx.tg.send_html(item.chat_id, &html, Some(&kb)).await {
                    Ok(_) => {
                        rem_ctx
                            .remember_fired_reminder(short_id, item.text.clone())
                            .await;
                        delivered_ids.push(item.id);
                    }
                    Err(err) => {
                        tracing::warn!(
                            "Failed to send due reminder {} (will retry): {}",
                            item.id,
                            err
                        );
                    }
                }
            }
            if !delivered_ids.is_empty() {
                let guard = rem_ctx.reminders.lock().unwrap_or_else(|e| e.into_inner());
                if let Err(err) = guard.ack_delivered(&delivered_ids) {
                    tracing::warn!("Failed to acknowledge delivered reminders: {}", err);
                }
            }
            if ticks.is_multiple_of(MEDIA_CLEANUP_TICKS) {
                let dir = rem_ctx.cfg.media_dir();
                let policy = rem_ctx.cfg.media_policy();
                let res = tokio::task::spawn_blocking(move || cleanup_media_dir(&dir, &policy))
                    .await
                    .ok();
                if let Some(report) = res.filter(|r| r.removed_files > 0) {
                    tracing::info!(
                        "Periodic media cleanup removed {} file(s) ({} bytes freed)",
                        report.removed_files,
                        report.freed_bytes
                    );
                }
            }
        }
    });

    let cleanup = cleanup_media_dir(&ctx.cfg.media_dir(), &ctx.cfg.media_policy());
    if cleanup.removed_files > 0 {
        tracing::info!(
            "Cleaned up {} old media file(s) ({} bytes freed)",
            cleanup.removed_files,
            cleanup.freed_bytes
        );
    }

    tracing::info!(
        "veron-bridge v{} started (allowed_users={}, agy={}, groq={}, mind={})",
        env!("CARGO_PKG_VERSION"),
        ctx.cfg.allowed_user_ids.len(),
        ctx.cfg.agy_bin.as_deref().unwrap_or("disabled"),
        if ctx.groq.is_configured() {
            "enabled"
        } else {
            "disabled"
        },
        if ctx.cfg.mind_enabled {
            "enabled"
        } else {
            "disabled"
        }
    );

    let offset_path = ctx.cfg.tg_offset_file();
    let mut offset: i64 = std::fs::read_to_string(&offset_path)
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(0);
    loop {
        tokio::select! {
            _ = shutdown_signal() => {
                let cancelled = ctx.cancel_all_active().await;
                if cancelled > 0 {
                    tracing::info!(
                        "Shutdown signal received, cancelled {} active agent task(s), stopping veron-bridge.",
                        cancelled
                    );
                } else {
                    tracing::info!("Shutdown signal received, stopping veron-bridge.");
                }
                break;
            }
            updates_res = ctx.tg.get_updates(offset, 30) => {
                match updates_res {
                    Ok(updates) => {
                        let prev_offset = offset;
                        for upd in updates {
                            offset = upd.update_id + 1;
                            if let Some(msg) = upd.message {
                                let ctx_c = ctx.clone();
                                tokio::spawn(async move {
                                    handle_message(ctx_c, msg).await;
                                });
                            } else if let Some(cb) = upd.callback_query {
                                let ctx_c = ctx.clone();
                                tokio::spawn(async move {
                                    handle_callback(ctx_c, cb).await;
                                });
                            } else if let Some(stopped) = upd.stopped_message_generation {
                                let ctx_c = ctx.clone();
                                tokio::spawn(async move {
                                    if ctx_c.cfg.is_authorized(Some(stopped.chat.id)) {
                                        let cancelled = ctx_c
                                            .cancel_by_draft(
                                                stopped.chat.id,
                                                stopped.draft_id,
                                                stopped.topic_id(),
                                            )
                                            .await;
                                        tracing::info!(
                                            "stopped_message_generation chat_id={} draft_id={} cancelled={}",
                                            stopped.chat.id,
                                            stopped.draft_id,
                                            cancelled
                                        );
                                    }
                                });
                            }
                        }
                        if offset != prev_offset {
                            let _ = crate::config::write_private_atomic(
                                &offset_path,
                                offset.to_string().as_bytes(),
                            );
                        }
                    }
                    Err(err) => {
                        tracing::warn!("getUpdates error: {}", err);
                        sleep(Duration::from_secs(3)).await;
                    }
                }
            }
        }
    }

    Ok(())
}

/// Splits a slash command like `/new@MyBot arg1 arg2` into `("/new", "arg1 arg2")`.
fn parse_command(text: &str) -> Option<(String, &str)> {
    if !text.starts_with('/') {
        return None;
    }
    let (raw_cmd, rest) = match text.find(char::is_whitespace) {
        Some(idx) => (&text[..idx], text[idx..].trim()),
        None => (text, ""),
    };
    let cmd = raw_cmd
        .split('@')
        .next()
        .unwrap_or(raw_cmd)
        .to_ascii_lowercase();
    Some((cmd, rest))
}

#[derive(Debug, PartialEq, Eq)]
enum ThreadsAction<'a> {
    Show,
    Switch(&'a str),
    Reset(Option<&'a str>),
    Delete(&'a str),
}

fn parse_threads_args(args: &str) -> ThreadsAction<'_> {
    let trimmed = args.trim();
    if trimmed.is_empty() {
        return ThreadsAction::Show;
    }
    let (first, rest) = match trimmed.find(char::is_whitespace) {
        Some(idx) => (&trimmed[..idx], trimmed[idx..].trim()),
        None => (trimmed, ""),
    };
    match first.to_ascii_lowercase().as_str() {
        "list" | "ls" => ThreadsAction::Show,
        "new" | "create" | "use" | "switch" => {
            if rest.is_empty() {
                ThreadsAction::Show
            } else {
                ThreadsAction::Switch(rest)
            }
        }
        "reset" | "clear" => {
            if rest.is_empty() {
                ThreadsAction::Reset(None)
            } else {
                ThreadsAction::Reset(Some(rest))
            }
        }
        "del" | "delete" | "rm" | "remove" => {
            if rest.is_empty() {
                ThreadsAction::Show
            } else {
                ThreadsAction::Delete(rest)
            }
        }
        _ => ThreadsAction::Switch(trimmed),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum LimitsAction<'a> {
    Show,
    Reset,
    SetTimeout(&'a str),
    SetBudget(&'a str),
}

fn parse_limits_args(args: &str) -> LimitsAction<'_> {
    let trimmed = args.trim();
    if trimmed.is_empty() {
        return LimitsAction::Show;
    }
    let (first, rest) = match trimmed.find(char::is_whitespace) {
        Some(idx) => (&trimmed[..idx], trimmed[idx..].trim()),
        None => (trimmed, ""),
    };
    match first.to_ascii_lowercase().as_str() {
        "reset" | "clear" => LimitsAction::Reset,
        "timeout" | "t" if !rest.is_empty() => LimitsAction::SetTimeout(rest),
        "budget" | "limit" | "tokens" | "b" if !rest.is_empty() => LimitsAction::SetBudget(rest),
        _ => LimitsAction::Show,
    }
}

#[derive(Debug, PartialEq, Eq)]
enum NotesAction<'a> {
    List,
    Search(&'a str),
    Delete(u64),
    InvalidDelete(&'a str),
}

fn parse_notes_args(args: &str) -> NotesAction<'_> {
    let trimmed = args.trim();
    if trimmed.is_empty() {
        return NotesAction::List;
    }
    let (first, rest) = match trimmed.find(char::is_whitespace) {
        Some(idx) => (&trimmed[..idx], trimmed[idx..].trim()),
        None => (trimmed, ""),
    };
    match first.to_ascii_lowercase().as_str() {
        "list" | "ls" if rest.is_empty() => NotesAction::List,
        "search" | "find" | "q" => {
            if rest.is_empty() {
                NotesAction::List
            } else {
                NotesAction::Search(rest)
            }
        }
        "del" | "delete" | "rm" | "remove" => {
            let cleaned = rest.trim().trim_start_matches('#');
            if cleaned.is_empty() {
                NotesAction::InvalidDelete(rest)
            } else if let Ok(id) = cleaned.parse::<u64>() {
                NotesAction::Delete(id)
            } else {
                NotesAction::InvalidDelete(rest)
            }
        }
        _ => NotesAction::Search(trimmed),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum ModeAction<'a> {
    Toggle,
    Status,
    Set(ChatEngine),
    Invalid(&'a str),
}

fn parse_mode_args(args: &str) -> ModeAction<'_> {
    let trimmed = args.trim();
    if trimmed.is_empty() {
        return ModeAction::Toggle;
    }
    if trimmed.eq_ignore_ascii_case("status") || trimmed.eq_ignore_ascii_case("show") {
        return ModeAction::Status;
    }
    match ChatEngine::parse(trimmed) {
        Some(engine) => ModeAction::Set(engine),
        None => ModeAction::Invalid(trimmed),
    }
}

fn parse_snooze_callback(rest: &str) -> Option<(&str, &str)> {
    let (preset, key) = rest.split_once(':')?;
    let preset = preset.trim();
    let key = key.trim();
    if preset.is_empty() || key.is_empty() {
        return None;
    }
    Some((preset, key))
}

async fn handle_callback(ctx: Arc<DaemonContext>, cb: TgCallbackQuery) {
    if !ctx.cfg.is_authorized(Some(cb.from.id)) {
        tracing::warn!(
            "Ignored unauthorized Telegram callback from user_id={}",
            cb.from.id
        );
        ctx.tg
            .answer_callback_query(&cb.id, Some("unauthorized"), false)
            .await;
        return;
    }

    let Some(msg) = cb.message else {
        ctx.tg.answer_callback_query(&cb.id, None, false).await;
        return;
    };
    let chat_id = msg.chat.id;
    let message_id = msg.message_id;
    let topic_id = msg.topic_id();
    let msg_text_fallback = msg.text.clone();
    let thread_key = ctx.state.resolve_thread_key(chat_id, topic_id);
    let lang = ctx.chat_lang(chat_id);
    let data = cb.data.unwrap_or_default();

    if let Some(val) = data.strip_prefix("ans:") {
        ctx.tg
            .answer_callback_query(&cb.id, Some(tr(lang, "sent", "отправлено")), false)
            .await;
        let prompt = val.trim().to_string();
        if !prompt.is_empty() {
            handle_agent_prompt(ctx, chat_id, topic_id, None, prompt, false).await;
        }
        return;
    }

    match data.as_str() {
        "exec:abort" => {
            let cancelled = ctx.cancel_active(chat_id, &thread_key).await;
            let notice = if cancelled {
                tr(lang, "aborting...", "останавливаю...")
            } else {
                tr(lang, "nothing running", "нет активных задач")
            };
            ctx.tg
                .answer_callback_query(&cb.id, Some(notice), false)
                .await;
        }
        "lang:toggle" => {
            let new_lang = lang.toggle();
            let _ = ctx.state.set_lang(chat_id, new_lang);
            ctx.tg
                .answer_callback_query(
                    &cb.id,
                    Some(&format!(
                        "{} → {}",
                        tr(new_lang, "lang", "язык"),
                        new_lang.native_name()
                    )),
                    false,
                )
                .await;
            let sess = ctx.state.get_session(chat_id);
            let timeout = ctx.usage.effective_timeout_secs(ctx.cfg.agy_timeout_secs);
            let (html, kb) = ui::render_agent(new_lang, &ctx.cfg, &sess, &thread_key, timeout);
            let _ = ctx
                .tg
                .edit_message_html(chat_id, message_id, &html, Some(&kb))
                .await;
        }
        "nav:console" => {
            ctx.set_pending_input(chat_id, topic_id, None).await;
            ctx.tg.answer_callback_query(&cb.id, None, false).await;
            let (st, tel) = tokio::join!(ctx.veron.get_status(), ctx.collect_telemetry());
            let sess = ctx.state.get_session(chat_id);
            let rem_count = ctx.list_reminders().len();
            let notes_count = ctx.notes_count();
            let today = ctx.usage.get_today();
            let daily_limit = ctx
                .usage
                .effective_daily_limit(ctx.cfg.agy_daily_token_limit);
            let (html, kb) = ui::render_console(
                lang,
                &ctx.cfg,
                &st,
                &sess,
                &thread_key,
                rem_count,
                notes_count,
                ctx.started_at.elapsed().as_secs(),
                &tel,
                today.total_tokens,
                daily_limit,
            );
            let _ = ctx
                .tg
                .edit_message_html(chat_id, message_id, &html, Some(&kb))
                .await;
        }
        "nav:notes" => {
            ctx.set_pending_input(chat_id, topic_id, None).await;
            ctx.tg.answer_callback_query(&cb.id, None, false).await;
            let notes = ctx.list_notes();
            let (html, kb) = ui::render_notes(lang, &notes, 0, None, false);
            let _ = ctx
                .tg
                .edit_message_html(chat_id, message_id, &html, Some(&kb))
                .await;
        }
        "note:new" => {
            ctx.set_pending_input(chat_id, topic_id, Some(PendingInput::Note))
                .await;
            ctx.tg
                .answer_callback_query(
                    &cb.id,
                    Some(tr(
                        lang,
                        "send text or voice note",
                        "отправь текст или голосовое",
                    )),
                    false,
                )
                .await;
            let notes = ctx.list_notes();
            let (html, kb) = ui::render_notes(lang, &notes, 0, None, true);
            let _ = ctx
                .tg
                .edit_message_html(chat_id, message_id, &html, Some(&kb))
                .await;
        }
        "note:cancel_new" => {
            ctx.set_pending_input(chat_id, topic_id, None).await;
            ctx.tg
                .answer_callback_query(&cb.id, Some(tr(lang, "cancelled", "отменено")), false)
                .await;
            let notes = ctx.list_notes();
            let (html, kb) = ui::render_notes(lang, &notes, 0, None, false);
            let _ = ctx
                .tg
                .edit_message_html(chat_id, message_id, &html, Some(&kb))
                .await;
        }
        "nav:agent" => {
            ctx.set_pending_input(chat_id, topic_id, None).await;
            ctx.tg.answer_callback_query(&cb.id, None, false).await;
            let sess = ctx.state.get_session(chat_id);
            let timeout = ctx.usage.effective_timeout_secs(ctx.cfg.agy_timeout_secs);
            let (html, kb) = ui::render_agent(lang, &ctx.cfg, &sess, &thread_key, timeout);
            let _ = ctx
                .tg
                .edit_message_html(chat_id, message_id, &html, Some(&kb))
                .await;
        }
        "nav:limits" => {
            ctx.set_pending_input(chat_id, topic_id, None).await;
            ctx.tg.answer_callback_query(&cb.id, None, false).await;
            let today = ctx.usage.get_today();
            let timeout = ctx.usage.effective_timeout_secs(ctx.cfg.agy_timeout_secs);
            let daily_limit = ctx
                .usage
                .effective_daily_limit(ctx.cfg.agy_daily_token_limit);
            let (html, kb) = ui::render_limits(lang, &today, timeout, daily_limit);
            let _ = ctx
                .tg
                .edit_message_html(chat_id, message_id, &html, Some(&kb))
                .await;
        }
        "limits:reset" => {
            let notice = match ctx.usage.reset_today() {
                Ok(()) => tr(lang, "daily usage reset", "дневной счётчик сброшен"),
                Err(_) => tr(lang, "reset failed", "ошибка сброса"),
            };
            ctx.tg
                .answer_callback_query(&cb.id, Some(notice), false)
                .await;
            let today = ctx.usage.get_today();
            let timeout = ctx.usage.effective_timeout_secs(ctx.cfg.agy_timeout_secs);
            let daily_limit = ctx
                .usage
                .effective_daily_limit(ctx.cfg.agy_daily_token_limit);
            let (html, kb) = ui::render_limits(lang, &today, timeout, daily_limit);
            let _ = ctx
                .tg
                .edit_message_html(chat_id, message_id, &html, Some(&kb))
                .await;
        }
        "nav:threads" => {
            ctx.set_pending_input(chat_id, topic_id, None).await;
            ctx.tg.answer_callback_query(&cb.id, None, false).await;
            let active = ctx.state.get_active_thread(chat_id);
            let list = ctx.state.list_named_threads(chat_id);
            let (html, kb) = ui::render_threads(lang, &active, topic_id, &list, false);
            let _ = ctx
                .tg
                .edit_message_html(chat_id, message_id, &html, Some(&kb))
                .await;
        }
        "thread:new" => {
            ctx.set_pending_input(chat_id, topic_id, Some(PendingInput::ThreadName))
                .await;
            ctx.tg
                .answer_callback_query(
                    &cb.id,
                    Some(tr(lang, "send new thread name", "введи имя нового треда")),
                    false,
                )
                .await;
            let active = ctx.state.get_active_thread(chat_id);
            let list = ctx.state.list_named_threads(chat_id);
            let (html, kb) = ui::render_threads(lang, &active, topic_id, &list, true);
            let _ = ctx
                .tg
                .edit_message_html(chat_id, message_id, &html, Some(&kb))
                .await;
        }
        "thread:cancel_new" => {
            ctx.set_pending_input(chat_id, topic_id, None).await;
            ctx.tg
                .answer_callback_query(&cb.id, Some(tr(lang, "cancelled", "отменено")), false)
                .await;
            let active = ctx.state.get_active_thread(chat_id);
            let list = ctx.state.list_named_threads(chat_id);
            let (html, kb) = ui::render_threads(lang, &active, topic_id, &list, false);
            let _ = ctx
                .tg
                .edit_message_html(chat_id, message_id, &html, Some(&kb))
                .await;
        }
        "thread:reset" => {
            ctx.set_pending_input(chat_id, topic_id, None).await;
            let _ = ctx.state.clear_thread_conversation(chat_id, &thread_key);
            ctx.clear_groq_history(chat_id, &thread_key).await;
            ctx.tg
                .answer_callback_query(
                    &cb.id,
                    Some(&format!("{} {}", tr(lang, "reset", "сброшен"), thread_key)),
                    false,
                )
                .await;
            let active = ctx.state.get_active_thread(chat_id);
            let list = ctx.state.list_named_threads(chat_id);
            let (html, kb) = ui::render_threads(lang, &active, topic_id, &list, false);
            let _ = ctx
                .tg
                .edit_message_html(chat_id, message_id, &html, Some(&kb))
                .await;
        }
        "agent:new" => {
            let _ = ctx.state.clear_thread_conversation(chat_id, &thread_key);
            ctx.clear_groq_history(chat_id, &thread_key).await;
            ctx.tg
                .answer_callback_query(
                    &cb.id,
                    Some(&format!(
                        "{} {}",
                        tr(lang, "cleared", "очищена"),
                        thread_key
                    )),
                    false,
                )
                .await;
            let sess = ctx.state.get_session(chat_id);
            let timeout = ctx.usage.effective_timeout_secs(ctx.cfg.agy_timeout_secs);
            let (html, kb) = ui::render_agent(lang, &ctx.cfg, &sess, &thread_key, timeout);
            let _ = ctx
                .tg
                .edit_message_html(chat_id, message_id, &html, Some(&kb))
                .await;
        }
        "nav:pc" => {
            ctx.set_pending_input(chat_id, topic_id, None).await;
            ctx.tg.answer_callback_query(&cb.id, None, false).await;
            let (st, sessions) = ctx.veron.fetch_dashboard().await;
            let (html, kb) = ui::render_pc(lang, &st, sessions.as_deref(), None);
            let _ = ctx
                .tg
                .edit_message_html(chat_id, message_id, &html, Some(&kb))
                .await;
        }
        "pc:screen" => {
            ctx.set_pending_input(chat_id, topic_id, None).await;
            ctx.tg
                .answer_callback_query(
                    &cb.id,
                    Some(tr(lang, "capturing screen...", "делаю скриншот...")),
                    false,
                )
                .await;
            ctx.tg
                .send_chat_action_in_thread(chat_id, topic_id, "upload_photo")
                .await;
            match ctx.veron.capture_screen(80).await {
                Ok(jpg) => {
                    if let Err(err) = ctx
                        .tg
                        .send_photo_in_thread(
                            chat_id,
                            topic_id,
                            jpg,
                            "pc_screen.jpg",
                            "{ veron // screen }",
                        )
                        .await
                    {
                        let _ = ctx
                            .tg
                            .send_html_in_thread(
                                chat_id,
                                topic_id,
                                &format!(
                                    "{}\n\n<code>error</code> {}",
                                    hud_header("pc // screen"),
                                    escape_html(&err)
                                ),
                                None,
                            )
                            .await;
                    }
                }
                Err(err) => {
                    let (st, sessions) = ctx.veron.fetch_dashboard().await;
                    let note = format!(
                        "<i>{}: {}</i>",
                        tr(lang, "screen error", "ошибка скриншота"),
                        escape_html(&err)
                    );
                    let (html, kb) = ui::render_pc(lang, &st, sessions.as_deref(), Some(&note));
                    let _ = ctx
                        .tg
                        .edit_message_html(chat_id, message_id, &html, Some(&kb))
                        .await;
                }
            }
        }
        "pc:sessions" => {
            ctx.set_pending_input(chat_id, topic_id, None).await;
            ctx.tg.answer_callback_query(&cb.id, None, false).await;
            let (st, sessions) = ctx.veron.fetch_dashboard().await;
            let (html, kb) = ui::render_pc(lang, &st, sessions.as_deref(), None);
            let _ = ctx
                .tg
                .edit_message_html(chat_id, message_id, &html, Some(&kb))
                .await;
        }
        "pc:clip" | "clip:read" => {
            ctx.set_pending_input(chat_id, topic_id, None).await;
            ctx.tg
                .answer_callback_query(
                    &cb.id,
                    Some(tr(lang, "reading clipboard...", "читаю буфер...")),
                    false,
                )
                .await;
            let (html, kb) = match ctx.veron.get_clipboard().await {
                Ok(clip) => ui::render_clipboard(lang, Some(&clip), None, false),
                Err(err) => {
                    let note = format!(
                        "<i>{}: {}</i>",
                        tr(lang, "clipboard error", "ошибка буфера"),
                        escape_html(&err)
                    );
                    ui::render_clipboard(lang, None, Some(&note), false)
                }
            };
            let _ = ctx
                .tg
                .edit_message_html(chat_id, message_id, &html, Some(&kb))
                .await;
        }
        "pc:clip:set" | "clip:set" => {
            ctx.set_pending_input(chat_id, topic_id, Some(PendingInput::Clipboard))
                .await;
            ctx.tg
                .answer_callback_query(
                    &cb.id,
                    Some(tr(lang, "send text to copy", "отправь текст для буфера")),
                    false,
                )
                .await;
            let (html, kb) = ui::render_clipboard(lang, None, None, true);
            let _ = ctx
                .tg
                .edit_message_html(chat_id, message_id, &html, Some(&kb))
                .await;
        }
        "clip:cancel" => {
            ctx.set_pending_input(chat_id, topic_id, None).await;
            ctx.tg
                .answer_callback_query(&cb.id, Some(tr(lang, "cancelled", "отменено")), false)
                .await;
            let (st, sessions) = ctx.veron.fetch_dashboard().await;
            let (html, kb) = ui::render_pc(lang, &st, sessions.as_deref(), None);
            let _ = ctx
                .tg
                .edit_message_html(chat_id, message_id, &html, Some(&kb))
                .await;
        }
        "nav:queue" => {
            ctx.tg.answer_callback_query(&cb.id, None, false).await;
            let items = ctx.list_reminders();
            let (html, kb) = ui::render_queue(lang, &items);
            let _ = ctx
                .tg
                .edit_message_html(chat_id, message_id, &html, Some(&kb))
                .await;
        }
        "models:refresh" => {
            ctx.tg
                .answer_callback_query(
                    &cb.id,
                    Some(tr(lang, "syncing models...", "обновляю модели...")),
                    false,
                )
                .await;
            render_models_into(ctx, chat_id, message_id, 0, true).await;
        }
        other => {
            if let Some(lang_raw) = other.strip_prefix("lang:set:") {
                if let Some(target) = BotLang::parse(lang_raw) {
                    let _ = ctx.state.set_lang(chat_id, target);
                    ctx.tg
                        .answer_callback_query(
                            &cb.id,
                            Some(&format!(
                                "{} → {}",
                                tr(target, "lang", "язык"),
                                target.native_name()
                            )),
                            false,
                        )
                        .await;
                    let (html, kb) = ui::render_lang_panel(target);
                    let _ = ctx
                        .tg
                        .edit_message_html(chat_id, message_id, &html, Some(&kb))
                        .await;
                    return;
                }
            }
            if let Some(eng_raw) = other.strip_prefix("agent:engine:") {
                if let Some(target) = ChatEngine::parse(eng_raw) {
                    if target == ChatEngine::Groq && !ctx.groq.is_configured() {
                        ctx.tg
                            .answer_callback_query(
                                &cb.id,
                                Some(tr(
                                    lang,
                                    "set GROQ_API_KEY in .env first",
                                    "сначала задай GROQ_API_KEY в .env",
                                )),
                                true,
                            )
                            .await;
                        return;
                    }
                    let _ = ctx.state.set_engine(chat_id, target);
                    ctx.tg
                        .answer_callback_query(
                            &cb.id,
                            Some(&format!(
                                "{} → {}",
                                tr(lang, "engine", "движок"),
                                target.label()
                            )),
                            false,
                        )
                        .await;
                    let sess = ctx.state.get_session(chat_id);
                    let timeout = ctx.usage.effective_timeout_secs(ctx.cfg.agy_timeout_secs);
                    let (html, kb) = ui::render_agent(lang, &ctx.cfg, &sess, &thread_key, timeout);
                    let _ = ctx
                        .tg
                        .edit_message_html(chat_id, message_id, &html, Some(&kb))
                        .await;
                    return;
                }
            }
            if let Some(eng_raw) = other.strip_prefix("mode:set:") {
                if let Some(target) = ChatEngine::parse(eng_raw) {
                    if target == ChatEngine::Groq && !ctx.groq.is_configured() {
                        ctx.tg
                            .answer_callback_query(
                                &cb.id,
                                Some(tr(
                                    lang,
                                    "set GROQ_API_KEY in .env first",
                                    "сначала задай GROQ_API_KEY в .env",
                                )),
                                true,
                            )
                            .await;
                        return;
                    }
                    let _ = ctx.state.set_engine(chat_id, target);
                    ctx.tg
                        .answer_callback_query(
                            &cb.id,
                            Some(&format!(
                                "{} → {}",
                                tr(lang, "mode", "режим"),
                                target.label()
                            )),
                            false,
                        )
                        .await;
                    let sess = ctx.state.get_session(chat_id);
                    let agy_model = sess
                        .model
                        .as_deref()
                        .or(ctx.cfg.agy_model.as_deref())
                        .unwrap_or(strings(lang).default_label);
                    let note = format!(
                        "<i>{} {}</i>",
                        tr(lang, "switched to", "переключено на"),
                        target.label()
                    );
                    let (html, kb) = ui::render_mode_panel(
                        lang,
                        sess.engine,
                        ctx.groq.is_configured(),
                        ctx.groq.chat_model(),
                        agy_model,
                        Some(&note),
                    );
                    let _ = ctx
                        .tg
                        .edit_message_html(chat_id, message_id, &html, Some(&kb))
                        .await;
                    return;
                }
            }
            if let Some(eff) = other.strip_prefix("agent:effort:") {
                if matches!(eff, "low" | "medium" | "high") {
                    let _ = ctx.state.set_effort(chat_id, Some(eff.to_string()));
                    ctx.tg
                        .answer_callback_query(&cb.id, Some(&format!("effort → {}", eff)), false)
                        .await;
                    let sess = ctx.state.get_session(chat_id);
                    let timeout = ctx.usage.effective_timeout_secs(ctx.cfg.agy_timeout_secs);
                    let (html, kb) = ui::render_agent(lang, &ctx.cfg, &sess, &thread_key, timeout);
                    let _ = ctx
                        .tg
                        .edit_message_html(chat_id, message_id, &html, Some(&kb))
                        .await;
                    return;
                }
            }
            if let Some(sec_str) = other.strip_prefix("limits:timeout:") {
                if let Ok(secs) = sec_str.parse::<u64>() {
                    let notice = match ctx.usage.set_timeout_secs(Some(secs)) {
                        Ok(_) => format!("{} → {}s", tr(lang, "timeout", "таймаут"), secs),
                        Err(err) => err,
                    };
                    ctx.tg
                        .answer_callback_query(&cb.id, Some(&notice), false)
                        .await;
                    let today = ctx.usage.get_today();
                    let timeout = ctx.usage.effective_timeout_secs(ctx.cfg.agy_timeout_secs);
                    let daily_limit = ctx
                        .usage
                        .effective_daily_limit(ctx.cfg.agy_daily_token_limit);
                    let (html, kb) = ui::render_limits(lang, &today, timeout, daily_limit);
                    let _ = ctx
                        .tg
                        .edit_message_html(chat_id, message_id, &html, Some(&kb))
                        .await;
                    return;
                }
            }
            if let Some(val_str) = other.strip_prefix("limits:budget:") {
                if let Ok(val) = val_str.parse::<u64>() {
                    let notice = match ctx.usage.set_daily_limit(Some(val)) {
                        Ok(_) => {
                            if val == 0 {
                                tr(lang, "budget → unlimited", "лимит → без лимита").to_string()
                            } else {
                                format!(
                                    "{} → {}/{}",
                                    tr(lang, "budget", "лимит"),
                                    format_tokens(val),
                                    tr(lang, "day", "день")
                                )
                            }
                        }
                        Err(err) => err,
                    };
                    ctx.tg
                        .answer_callback_query(&cb.id, Some(&notice), false)
                        .await;
                    let today = ctx.usage.get_today();
                    let timeout = ctx.usage.effective_timeout_secs(ctx.cfg.agy_timeout_secs);
                    let daily_limit = ctx
                        .usage
                        .effective_daily_limit(ctx.cfg.agy_daily_token_limit);
                    let (html, kb) = ui::render_limits(lang, &today, timeout, daily_limit);
                    let _ = ctx
                        .tg
                        .edit_message_html(chat_id, message_id, &html, Some(&kb))
                        .await;
                    return;
                }
            }
            if let Some(name) = other.strip_prefix("thread:set:") {
                ctx.set_pending_input(chat_id, topic_id, None).await;
                let notice = match ctx.state.switch_or_create_thread(chat_id, name) {
                    Ok((resolved, _)) => format!("{} → {}", tr(lang, "thread", "тред"), resolved),
                    Err(err) => err,
                };
                ctx.tg
                    .answer_callback_query(&cb.id, Some(&notice), false)
                    .await;
                let active = ctx.state.get_active_thread(chat_id);
                let list = ctx.state.list_named_threads(chat_id);
                let (html, kb) = ui::render_threads(lang, &active, topic_id, &list, false);
                let _ = ctx
                    .tg
                    .edit_message_html(chat_id, message_id, &html, Some(&kb))
                    .await;
                return;
            }
            if let Some(name) = other.strip_prefix("thread:del:") {
                ctx.set_pending_input(chat_id, topic_id, None).await;
                let notice = match ctx.state.delete_thread(chat_id, name) {
                    Ok(true) => {
                        ctx.clear_groq_history(chat_id, name).await;
                        format!("{} {}", tr(lang, "deleted", "удалён"), name)
                    }
                    Ok(false) => tr(lang, "thread not found", "тред не найден").to_string(),
                    Err(err) => err,
                };
                ctx.tg
                    .answer_callback_query(&cb.id, Some(&notice), false)
                    .await;
                let active = ctx.state.get_active_thread(chat_id);
                let list = ctx.state.list_named_threads(chat_id);
                let (html, kb) = ui::render_threads(lang, &active, topic_id, &list, false);
                let _ = ctx
                    .tg
                    .edit_message_html(chat_id, message_id, &html, Some(&kb))
                    .await;
                return;
            }
            if let Some(page_str) = other.strip_prefix("notes:page:") {
                ctx.set_pending_input(chat_id, topic_id, None).await;
                let page = page_str.parse::<usize>().unwrap_or(0);
                ctx.tg.answer_callback_query(&cb.id, None, false).await;
                let notes = ctx.list_notes();
                let (html, kb) = ui::render_notes(lang, &notes, page, None, false);
                let _ = ctx
                    .tg
                    .edit_message_html(chat_id, message_id, &html, Some(&kb))
                    .await;
                return;
            }
            if let Some(rest) = other.strip_prefix("note:del:") {
                ctx.set_pending_input(chat_id, topic_id, None).await;
                let mut parts = rest.split(':');
                let note_id = parts.next().and_then(|s| s.parse::<u64>().ok());
                let page = parts
                    .next()
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(0);
                let notice = match note_id {
                    Some(id) => {
                        let deleted = {
                            let guard = ctx.notes.lock().unwrap_or_else(|e| e.into_inner());
                            guard.delete(id)
                        };
                        match deleted {
                            Ok(true) => format!("{} #{}", tr(lang, "deleted", "удалена"), id),
                            Ok(false) => {
                                tr(lang, "note not found", "заметка не найдена").to_string()
                            }
                            Err(err) => err,
                        }
                    }
                    None => tr(lang, "invalid note id", "неверный ID заметки").to_string(),
                };
                ctx.tg
                    .answer_callback_query(&cb.id, Some(&notice), false)
                    .await;
                let notes = ctx.list_notes();
                let (html, kb) = ui::render_notes(lang, &notes, page, None, false);
                let _ = ctx
                    .tg
                    .edit_message_html(chat_id, message_id, &html, Some(&kb))
                    .await;
                return;
            }
            if let Some(page_str) = other.strip_prefix("models:page:") {
                let page = page_str.parse::<usize>().unwrap_or(0);
                ctx.tg.answer_callback_query(&cb.id, None, false).await;
                render_models_into(ctx, chat_id, message_id, page, false).await;
                return;
            }
            if let Some(model_id) = other.strip_prefix("models:set:") {
                let notice = if model_id == "__default__" {
                    let _ = ctx.state.set_model(chat_id, None);
                    tr(lang, "model → default", "модель → по умолчанию").to_string()
                } else {
                    let _ = ctx.state.set_model(chat_id, Some(model_id.to_string()));
                    format!("{} → {}", tr(lang, "model", "модель"), model_id)
                };
                ctx.tg
                    .answer_callback_query(&cb.id, Some(&notice), false)
                    .await;
                render_models_into(ctx, chat_id, message_id, 0, false).await;
                return;
            }
            if let Some(rest) = other.strip_prefix("rem:snooze:") {
                let Some((preset, short_key)) = parse_snooze_callback(rest) else {
                    ctx.tg
                        .answer_callback_query(
                            &cb.id,
                            Some(tr(lang, "invalid snooze action", "неверное действие")),
                            false,
                        )
                        .await;
                    return;
                };
                let rem_text = match ctx.take_fired_reminder(short_key).await {
                    Some(t) => t,
                    None => msg_text_fallback
                        .as_deref()
                        .and_then(extract_reminder_text_from_message)
                        .unwrap_or_default(),
                };
                if rem_text.is_empty() {
                    ctx.tg
                        .answer_callback_query(
                            &cb.id,
                            Some(tr(
                                lang,
                                "reminder text expired",
                                "текст напоминания устарел",
                            )),
                            false,
                        )
                        .await;
                    return;
                }
                match compute_snooze_due(Local::now(), preset) {
                    Ok((new_due, label)) => {
                        let add_res = {
                            let guard = ctx.reminders.lock().unwrap_or_else(|e| e.into_inner());
                            guard.add(chat_id, new_due, rem_text.clone())
                        };
                        match add_res {
                            Ok(saved) => {
                                let local_str = saved
                                    .due_at
                                    .with_timezone(&Local)
                                    .format("%H:%M")
                                    .to_string();
                                ctx.tg
                                    .answer_callback_query(
                                        &cb.id,
                                        Some(&format!(
                                            "{} → {}",
                                            tr(lang, "snoozed", "отложено"),
                                            local_str
                                        )),
                                        false,
                                    )
                                    .await;
                                let (html, kb) = ui::render_snoozed_reminder(
                                    lang,
                                    &saved.text,
                                    saved.due_at,
                                    label,
                                );
                                let _ = ctx
                                    .tg
                                    .edit_message_html(chat_id, message_id, &html, Some(&kb))
                                    .await;
                            }
                            Err(err) => {
                                ctx.tg.answer_callback_query(&cb.id, Some(&err), true).await;
                            }
                        }
                    }
                    Err(err) => {
                        ctx.tg
                            .answer_callback_query(&cb.id, Some(&err), false)
                            .await;
                    }
                }
                return;
            }
            if let Some(short_key) = other.strip_prefix("rem:done:") {
                let rem_text = match ctx.take_fired_reminder(short_key).await {
                    Some(t) => t,
                    None => msg_text_fallback
                        .as_deref()
                        .and_then(extract_reminder_text_from_message)
                        .unwrap_or_else(|| tr(lang, "reminder", "напоминание").to_string()),
                };
                ctx.tg
                    .answer_callback_query(&cb.id, Some(tr(lang, "done", "готово")), false)
                    .await;
                let html = ui::render_dismissed_reminder(lang, &rem_text);
                let _ = ctx
                    .tg
                    .edit_message_html(chat_id, message_id, &html, None)
                    .await;
                return;
            }
            if let Some(id_prefix) = other.strip_prefix("rem:del:") {
                let removed = {
                    let guard = ctx.reminders.lock().unwrap_or_else(|e| e.into_inner());
                    let full_id = guard
                        .list()
                        .into_iter()
                        .find(|r| r.id.starts_with(id_prefix))
                        .map(|r| r.id);
                    match full_id {
                        Some(id) => guard.remove_by_id(&id).unwrap_or(false),
                        None => false,
                    }
                };
                let notice = if removed {
                    tr(lang, "removed", "удалено")
                } else {
                    tr(lang, "not found", "не найдено")
                };
                ctx.tg
                    .answer_callback_query(&cb.id, Some(notice), false)
                    .await;
                let items = ctx.list_reminders();
                let (html, kb) = ui::render_queue(lang, &items);
                let _ = ctx
                    .tg
                    .edit_message_html(chat_id, message_id, &html, Some(&kb))
                    .await;
                return;
            }
            ctx.tg.answer_callback_query(&cb.id, None, false).await;
        }
    }
}

async fn render_models_into(
    ctx: Arc<DaemonContext>,
    chat_id: i64,
    message_id: i64,
    page: usize,
    force_refresh: bool,
) {
    let lang = ctx.chat_lang(chat_id);
    let sess = ctx.state.get_session(chat_id);
    let cur = sess.model.as_deref().or(ctx.cfg.agy_model.as_deref());
    let (html, kb) = match ctx.fetch_models(force_refresh).await {
        Ok(models) => ui::render_models(lang, &models, cur, page, None),
        Err(err) => ui::render_models(lang, &[], cur, 0, Some(&err)),
    };
    let _ = ctx
        .tg
        .edit_message_html(chat_id, message_id, &html, Some(&kb))
        .await;
}

async fn handle_message(ctx: Arc<DaemonContext>, msg: TgMessage) {
    let user_id = msg.from.as_ref().map(|u| u.id);
    if !ctx.cfg.is_authorized(user_id) {
        tracing::warn!(
            "Ignored unauthorized Telegram message from user_id={:?} chat_id={}",
            user_id,
            msg.chat.id
        );
        return;
    }

    let text = msg
        .text
        .as_deref()
        .or(msg.caption.as_deref())
        .unwrap_or("")
        .trim();
    let has_photo = msg.photo.as_ref().is_some_and(|p| !p.is_empty());
    let has_document = msg.document.is_some();
    let has_voice = msg.voice.is_some();
    let has_audio = msg.audio.is_some();
    let has_attachment = has_photo || has_document || has_voice || has_audio;
    if text.is_empty() && !has_attachment {
        return;
    }

    let chat_id = msg.chat.id;
    let user_msg_id = msg.message_id;
    let topic_id = msg.topic_id();
    let thread_key = ctx.state.resolve_thread_key(chat_id, topic_id);
    let lang = ctx.chat_lang(chat_id);

    if !has_attachment {
        if let Some((cmd, args)) = parse_command(text) {
            ctx.set_pending_input(chat_id, topic_id, None).await;
            match cmd.as_str() {
                "/start" | "/status" | "/menu" => {
                    let (st, tel) = tokio::join!(ctx.veron.get_status(), ctx.collect_telemetry());
                    if args.eq_ignore_ascii_case("widget") || args.eq_ignore_ascii_case("hud") {
                        let widget_html = ui::render_status_widget_html(
                            lang,
                            &st,
                            &tel,
                            ctx.started_at.elapsed().as_secs(),
                        );
                        let kb = InlineKeyboard::new(vec![vec![InlineButton::new(
                            strings(lang).btn_console,
                            "nav:console",
                        )]]);
                        match ctx
                            .tg
                            .send_widget_in_thread(
                                chat_id,
                                topic_id,
                                &widget_html,
                                None,
                                Some(210),
                                Some("veron // live hud"),
                                Some(&kb),
                            )
                            .await
                        {
                            Ok(_) => return,
                            Err(err) => {
                                tracing::warn!(
                                    "sendWidget failed for /status widget, falling back to HTML console: {}",
                                    err
                                );
                            }
                        }
                    }
                    let sess = ctx.state.get_session(chat_id);
                    let rem_count = ctx.list_reminders().len();
                    let notes_count = ctx.notes_count();
                    let today = ctx.usage.get_today();
                    let daily_limit = ctx
                        .usage
                        .effective_daily_limit(ctx.cfg.agy_daily_token_limit);
                    let (html, kb) = ui::render_console(
                        lang,
                        &ctx.cfg,
                        &st,
                        &sess,
                        &thread_key,
                        rem_count,
                        notes_count,
                        ctx.started_at.elapsed().as_secs(),
                        &tel,
                        today.total_tokens,
                        daily_limit,
                    );
                    let _ = ctx
                        .tg
                        .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                        .await;
                    return;
                }
                "/lang" | "/language" => {
                    let trimmed = args.trim();
                    if trimmed.is_empty() {
                        let (html, kb) = ui::render_lang_panel(lang);
                        let _ = ctx
                            .tg
                            .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                            .await;
                    } else if trimmed.eq_ignore_ascii_case("toggle") {
                        let target = lang.toggle();
                        let _ = ctx.state.set_lang(chat_id, target);
                        let (html, kb) = ui::render_lang_panel(target);
                        let _ = ctx
                            .tg
                            .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                            .await;
                    } else if let Some(target) = BotLang::parse(trimmed) {
                        let _ = ctx.state.set_lang(chat_id, target);
                        let (html, kb) = ui::render_lang_panel(target);
                        let _ = ctx
                            .tg
                            .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                            .await;
                    } else {
                        let html = format!(
                            "{}\n\n<i>{}</i>",
                            hud_header(tr(lang, "lang", "язык")),
                            tr(
                                lang,
                                "use <code>/lang en</code> or <code>/lang ru</code>",
                                "используйте <code>/lang ru</code> или <code>/lang en</code>"
                            )
                        );
                        let _ = ctx
                            .tg
                            .send_html_in_thread(chat_id, topic_id, &html, None)
                            .await;
                    }
                    return;
                }
                "/limits" | "/usage" => {
                    let note: Option<String> = match parse_limits_args(args) {
                        LimitsAction::Show => None,
                        LimitsAction::Reset => match ctx.usage.reset_today() {
                            Ok(()) => Some(format!(
                                "<i>{}</i>",
                                tr(
                                    lang,
                                    "daily token counters reset",
                                    "дневные счётчики токенов сброшены"
                                )
                            )),
                            Err(err) => Some(format!("<code>error</code> {}", escape_html(&err))),
                        },
                        LimitsAction::SetTimeout(raw) => {
                            let res = if raw.eq_ignore_ascii_case("default")
                                || raw.eq_ignore_ascii_case("reset")
                            {
                                ctx.usage.set_timeout_secs(None).map(|_| {
                                    format!(
                                        "{} ({}s)",
                                        strings(lang).default_label,
                                        ctx.cfg.agy_timeout_secs
                                    )
                                })
                            } else {
                                match raw.trim_end_matches('s').parse::<u64>() {
                                    Ok(secs) => ctx
                                        .usage
                                        .set_timeout_secs(Some(secs))
                                        .map(|_| format!("{}s", secs)),
                                    Err(_) => Err(format!(
                                        "{}: {}",
                                        tr(lang, "Invalid timeout value", "Неверный таймаут"),
                                        raw
                                    )),
                                }
                            };
                            Some(match res {
                                Ok(val) => format!(
                                    "<i>{} → {}</i>",
                                    tr(lang, "timeout", "таймаут"),
                                    escape_html(&val)
                                ),
                                Err(err) => format!("<code>error</code> {}", escape_html(&err)),
                            })
                        }
                        LimitsAction::SetBudget(raw) => {
                            let res = if raw.eq_ignore_ascii_case("default") {
                                ctx.usage.set_daily_limit(None).map(|_| {
                                    if ctx.cfg.agy_daily_token_limit == 0 {
                                        format!(
                                            "{} ({})",
                                            strings(lang).default_label,
                                            strings(lang).unlimited_label
                                        )
                                    } else {
                                        format!(
                                            "{} ({}/{})",
                                            strings(lang).default_label,
                                            format_tokens(ctx.cfg.agy_daily_token_limit),
                                            tr(lang, "day", "день")
                                        )
                                    }
                                })
                            } else {
                                parse_token_budget(raw).and_then(|val| {
                                    ctx.usage.set_daily_limit(Some(val)).map(|_| {
                                        if val == 0 {
                                            strings(lang).unlimited_label.to_string()
                                        } else {
                                            format!(
                                                "{}/{}",
                                                format_tokens(val),
                                                tr(lang, "day", "день")
                                            )
                                        }
                                    })
                                })
                            };
                            Some(match res {
                                Ok(val) => format!(
                                    "<i>{} → {}</i>",
                                    tr(lang, "budget", "бюджет"),
                                    escape_html(&val)
                                ),
                                Err(err) => format!("<code>error</code> {}", escape_html(&err)),
                            })
                        }
                    };
                    let today = ctx.usage.get_today();
                    let timeout = ctx.usage.effective_timeout_secs(ctx.cfg.agy_timeout_secs);
                    let daily_limit = ctx
                        .usage
                        .effective_daily_limit(ctx.cfg.agy_daily_token_limit);
                    let (panel, kb) = ui::render_limits(lang, &today, timeout, daily_limit);
                    let html = match note {
                        Some(n) => format!("{}\n\n{}", panel, n),
                        None => panel,
                    };
                    let _ = ctx
                        .tg
                        .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                        .await;
                    return;
                }
                "/help" => {
                    let (html, kb) = ui::render_help(lang, ctx.cfg.telegram_topics_enabled);
                    let _ = ctx
                        .tg
                        .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                        .await;
                    return;
                }
                "/threads" | "/thread" => {
                    match parse_threads_args(args) {
                        ThreadsAction::Show => {
                            let active = ctx.state.get_active_thread(chat_id);
                            let list = ctx.state.list_named_threads(chat_id);
                            let (html, kb) =
                                ui::render_threads(lang, &active, topic_id, &list, false);
                            let _ = ctx
                                .tg
                                .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                                .await;
                        }
                        ThreadsAction::Switch(raw_name) => {
                            match ctx.state.switch_or_create_thread(chat_id, raw_name) {
                                Ok((name, created)) => {
                                    let verb = if created {
                                        tr(lang, "created", "создан")
                                    } else {
                                        tr(lang, "switched", "переключено")
                                    };
                                    let active = ctx.state.get_active_thread(chat_id);
                                    let list = ctx.state.list_named_threads(chat_id);
                                    let (panel, kb) =
                                        ui::render_threads(lang, &active, topic_id, &list, false);
                                    let html = format!(
                                        "{}\n\n<i>{} → {}</i>",
                                        panel,
                                        verb,
                                        escape_html(&name)
                                    );
                                    let _ = ctx
                                        .tg
                                        .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                                        .await;
                                }
                                Err(err) => {
                                    let html = format!(
                                        "{}\n\n<code>error</code> {}",
                                        hud_header("threads"),
                                        escape_html(&err)
                                    );
                                    let _ = ctx
                                        .tg
                                        .send_html_in_thread(chat_id, topic_id, &html, None)
                                        .await;
                                }
                            }
                        }
                        ThreadsAction::Reset(target) => {
                            let key = match target {
                                Some(raw) => match crate::state::normalize_thread_name(raw) {
                                    Ok(n) => n,
                                    Err(err) => {
                                        let html = format!(
                                            "{}\n\n<code>error</code> {}",
                                            hud_header("threads"),
                                            escape_html(&err)
                                        );
                                        let _ = ctx
                                            .tg
                                            .send_html_in_thread(chat_id, topic_id, &html, None)
                                            .await;
                                        return;
                                    }
                                },
                                None => thread_key.clone(),
                            };
                            let html = match ctx.state.clear_thread_conversation(chat_id, &key) {
                                Ok(Some(prev)) => {
                                    let short: String = prev.chars().take(8).collect();
                                    format!(
                                        "{}\n\n<code>thread  </code> <code>{}</code> {} (<code>{}</code>)",
                                        hud_header("threads"),
                                        escape_html(&key),
                                        tr(lang, "cleared", "очищен"),
                                        escape_html(&short)
                                    )
                                }
                                Ok(None) => format!(
                                    "{}\n\n<code>thread  </code> <code>{}</code> {}",
                                    hud_header("threads"),
                                    escape_html(&key),
                                    tr(lang, "ready (fresh)", "готов (новый)")
                                ),
                                Err(err) => format!(
                                    "{}\n\n<code>error</code> {}",
                                    hud_header("threads"),
                                    escape_html(&err)
                                ),
                            };
                            ctx.clear_groq_history(chat_id, &key).await;
                            let _ = ctx
                                .tg
                                .send_html_in_thread(chat_id, topic_id, &html, None)
                                .await;
                        }
                        ThreadsAction::Delete(raw_name) => {
                            match ctx.state.delete_thread(chat_id, raw_name) {
                                Ok(removed) => {
                                    if removed {
                                        if let Ok(norm) =
                                            crate::state::normalize_thread_name(raw_name)
                                        {
                                            ctx.clear_groq_history(chat_id, &norm).await;
                                        }
                                    }
                                    let active = ctx.state.get_active_thread(chat_id);
                                    let list = ctx.state.list_named_threads(chat_id);
                                    let (panel, kb) =
                                        ui::render_threads(lang, &active, topic_id, &list, false);
                                    let note = if removed {
                                        format!(
                                            "<i>{} {}</i>",
                                            tr(lang, "removed", "удалён"),
                                            escape_html(raw_name)
                                        )
                                    } else {
                                        format!(
                                            "<i>{} '{}' {}</i>",
                                            tr(lang, "thread", "тред"),
                                            escape_html(raw_name),
                                            tr(lang, "not found", "не найден")
                                        )
                                    };
                                    let html = format!("{}\n\n{}", panel, note);
                                    let _ = ctx
                                        .tg
                                        .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                                        .await;
                                }
                                Err(err) => {
                                    let html = format!(
                                        "{}\n\n<code>error</code> {}",
                                        hud_header("threads"),
                                        escape_html(&err)
                                    );
                                    let _ = ctx
                                        .tg
                                        .send_html_in_thread(chat_id, topic_id, &html, None)
                                        .await;
                                }
                            }
                        }
                    }
                    return;
                }
                "/topic" => {
                    if !ctx.cfg.telegram_topics_enabled {
                        let html = format!(
                            "{}\n\n<i>{}</i>",
                            hud_header("topic"),
                            tr(
                                lang,
                                "Telegram topics are disabled (set <code>TELEGRAM_TOPICS_ENABLED=true</code> in .env to enable, or use <code>/threads</code>).",
                                "Топики Telegram отключены (включите <code>TELEGRAM_TOPICS_ENABLED=true</code> в .env или используйте <code>/threads</code>)."
                            )
                        );
                        let _ = ctx
                            .tg
                            .send_html_in_thread(chat_id, topic_id, &html, None)
                            .await;
                        return;
                    }
                    let topic_name = args.trim();
                    if topic_name.is_empty() {
                        let html = format!(
                            "{}\n\n<code>usage   </code> <code>/topic &lt;name&gt;</code>\n<i>{}</i>",
                            hud_header("topic"),
                            tr(
                                lang,
                                "creates a new private-chat forum topic with an isolated agent session",
                                "создаёт новый топик в чате с изолированной сессией агента"
                            )
                        );
                        let _ = ctx
                            .tg
                            .send_html_in_thread(chat_id, topic_id, &html, None)
                            .await;
                        return;
                    }
                    match ctx.tg.create_forum_topic(chat_id, topic_name).await {
                        Ok(topic) => {
                            let welcome = format!(
                                "{}\n\n<code>topic   </code> <b>{}</b>\n<code>thread  </code> <code>topic:{}</code>\n<i>{}</i>",
                                hud_header("topic"),
                                escape_html(&topic.name),
                                topic.message_thread_id,
                                tr(
                                    lang,
                                    "isolated session ready — send messages here",
                                    "изолированная сессия готова — пишите сообщения сюда"
                                )
                            );
                            let _ = ctx
                                .tg
                                .send_html_in_thread(
                                    chat_id,
                                    Some(topic.message_thread_id),
                                    &welcome,
                                    None,
                                )
                                .await;
                            let confirm = format!(
                                "{}\n\n▸ {} <b>{}</b> (<code>#{}</code>)",
                                hud_header("topic"),
                                tr(lang, "created topic", "создан топик"),
                                escape_html(&topic.name),
                                topic.message_thread_id
                            );
                            let _ = ctx
                                .tg
                                .send_html_in_thread(chat_id, topic_id, &confirm, None)
                                .await;
                        }
                        Err(err) => {
                            let html = format!(
                                "{}\n\n<code>error</code> {}\n<i>{}</i>",
                                hud_header("topic // error"),
                                escape_html(&err),
                                tr(
                                    lang,
                                    "tip: private-chat topics require Bot API 9.4+ and topic mode enabled",
                                    "подсказка: топики в личном чате требуют Bot API 9.4+ и включённый режим топиков"
                                )
                            );
                            let _ = ctx
                                .tg
                                .send_html_in_thread(chat_id, topic_id, &html, None)
                                .await;
                        }
                    }
                    return;
                }
                "/cancel" | "/stop" => {
                    let cancelled = ctx.cancel_active(chat_id, &thread_key).await;
                    let body = if cancelled {
                        format!(
                            "{}\n\n▸ <code>{}</code>",
                            hud_header("exec"),
                            tr(lang, "abort signal sent", "сигнал остановки отправлен")
                        )
                    } else {
                        format!(
                            "{}\n\n<i>{}</i>",
                            hud_header("exec"),
                            tr(lang, "no active request", "нет активного запроса")
                        )
                    };
                    let _ = ctx
                        .tg
                        .send_html_in_thread(chat_id, topic_id, &body, None)
                        .await;
                    return;
                }
                "/new" | "/reset" => {
                    ctx.clear_groq_history(chat_id, &thread_key).await;
                    let html = match ctx.state.clear_thread_conversation(chat_id, &thread_key) {
                        Ok(Some(prev)) => {
                            let short: String = prev.chars().take(8).collect();
                            format!(
                                "{}\n\n<code>thread  </code> <code>{}</code>\n<code>session </code> {} (<code>{}</code>)",
                                hud_header("agent"),
                                escape_html(&thread_key),
                                tr(lang, "cleared", "очищена"),
                                escape_html(&short)
                            )
                        }
                        Ok(None) => {
                            format!(
                                "{}\n\n<code>thread  </code> <code>{}</code>\n<code>session </code> {}",
                                hud_header("agent"),
                                escape_html(&thread_key),
                                tr(lang, "ready (fresh)", "готова (новая)")
                            )
                        }
                        Err(err) => {
                            format!(
                                "{}\n\n<code>error   </code> {}",
                                hud_header("agent"),
                                escape_html(&err)
                            )
                        }
                    };
                    let _ = ctx
                        .tg
                        .send_html_in_thread(chat_id, topic_id, &html, None)
                        .await;
                    return;
                }
                "/model" => {
                    if args.is_empty() {
                        let sess = ctx.state.get_session(chat_id);
                        let cur = sess.model.as_deref().or(ctx.cfg.agy_model.as_deref());
                        let (html, kb) = match ctx.fetch_models(false).await {
                            Ok(models) => ui::render_models(lang, &models, cur, 0, None),
                            Err(err) => ui::render_models(lang, &[], cur, 0, Some(&err)),
                        };
                        let _ = ctx
                            .tg
                            .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                            .await;
                    } else if args.eq_ignore_ascii_case("default")
                        || args.eq_ignore_ascii_case("reset")
                    {
                        let _ = ctx.state.set_model(chat_id, None);
                        let html = format!(
                            "{}\n\n<code>model   </code> <code>{}</code>",
                            hud_header("agent"),
                            strings(lang).default_label
                        );
                        let _ = ctx
                            .tg
                            .send_html_in_thread(chat_id, topic_id, &html, None)
                            .await;
                    } else {
                        let _ = ctx.state.set_model(chat_id, Some(args.to_string()));
                        let html = format!(
                            "{}\n\n<code>model   </code> <code>{}</code>",
                            hud_header("agent"),
                            escape_html(args)
                        );
                        let _ = ctx
                            .tg
                            .send_html_in_thread(chat_id, topic_id, &html, None)
                            .await;
                    }
                    return;
                }
                "/mode" => {
                    let sess = ctx.state.get_session(chat_id);
                    let agy_model = sess
                        .model
                        .as_deref()
                        .or(ctx.cfg.agy_model.as_deref())
                        .unwrap_or(strings(lang).default_label);
                    let (new_engine, note) = match parse_mode_args(args) {
                        ModeAction::Status => (sess.engine, None),
                        ModeAction::Toggle => {
                            let target = sess.engine.toggle();
                            if target == ChatEngine::Groq && !ctx.groq.is_configured() {
                                (
                                    ChatEngine::Agy,
                                    Some(format!(
                                        "<i>{}</i>",
                                        tr(
                                            lang,
                                            "GROQ_API_KEY is not set — staying on AGY",
                                            "GROQ_API_KEY не задан — остаёмся на AGY"
                                        )
                                    )),
                                )
                            } else {
                                let _ = ctx.state.set_engine(chat_id, target);
                                (
                                    target,
                                    Some(format!(
                                        "<i>{} {}</i>",
                                        tr(lang, "switched to", "переключено на"),
                                        target.label()
                                    )),
                                )
                            }
                        }
                        ModeAction::Set(target) => {
                            if target == ChatEngine::Groq && !ctx.groq.is_configured() {
                                (
                                    sess.engine,
                                    Some(format!(
                                        "<i>{}</i>",
                                        tr(
                                            lang,
                                            "GROQ_API_KEY is not set in .env",
                                            "GROQ_API_KEY не задан в .env"
                                        )
                                    )),
                                )
                            } else {
                                let _ = ctx.state.set_engine(chat_id, target);
                                (
                                    target,
                                    Some(format!(
                                        "<i>{} → {}</i>",
                                        tr(lang, "mode", "режим"),
                                        target.label()
                                    )),
                                )
                            }
                        }
                        ModeAction::Invalid(bad) => (
                            sess.engine,
                            Some(format!(
                                "<i>{} '{}' — {}</i>",
                                tr(lang, "unknown mode", "неизвестный режим"),
                                escape_html(bad),
                                tr(
                                    lang,
                                    "use agy, groq, or status",
                                    "используйте agy, groq или status"
                                )
                            )),
                        ),
                    };
                    let (html, kb) = ui::render_mode_panel(
                        lang,
                        new_engine,
                        ctx.groq.is_configured(),
                        ctx.groq.chat_model(),
                        agy_model,
                        note.as_deref(),
                    );
                    let _ = ctx
                        .tg
                        .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                        .await;
                    return;
                }
                "/effort" => {
                    if args.is_empty() {
                        let sess = ctx.state.get_session(chat_id);
                        let timeout = ctx.usage.effective_timeout_secs(ctx.cfg.agy_timeout_secs);
                        let (html, kb) =
                            ui::render_agent(lang, &ctx.cfg, &sess, &thread_key, timeout);
                        let _ = ctx
                            .tg
                            .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                            .await;
                    } else if args.eq_ignore_ascii_case("default")
                        || args.eq_ignore_ascii_case("reset")
                    {
                        let _ = ctx.state.set_effort(chat_id, None);
                        let html = format!(
                            "{}\n\n<code>effort  </code> <code>{}</code> ({})",
                            hud_header("agent"),
                            escape_html(&ctx.cfg.agy_effort),
                            strings(lang).default_label
                        );
                        let _ = ctx
                            .tg
                            .send_html_in_thread(chat_id, topic_id, &html, None)
                            .await;
                    } else {
                        let val = args.to_ascii_lowercase();
                        if matches!(val.as_str(), "low" | "medium" | "high") {
                            let _ = ctx.state.set_effort(chat_id, Some(val.clone()));
                            let html = format!(
                                "{}\n\n<code>effort  </code> <code>{}</code>",
                                hud_header("agent"),
                                escape_html(&val)
                            );
                            let _ = ctx
                                .tg
                                .send_html_in_thread(chat_id, topic_id, &html, None)
                                .await;
                        } else {
                            let html = format!(
                                "{}\n\n<i>{}</i>",
                                hud_header("agent"),
                                tr(
                                    lang,
                                    "valid values: low · medium · high · default",
                                    "допустимые значения: low · medium · high · default"
                                )
                            );
                            let _ = ctx
                                .tg
                                .send_html_in_thread(chat_id, topic_id, &html, None)
                                .await;
                        }
                    }
                    return;
                }
                "/screen" => {
                    ctx.tg
                        .send_chat_action_in_thread(chat_id, topic_id, "upload_photo")
                        .await;
                    match ctx.veron.capture_screen(80).await {
                        Ok(jpg) => {
                            if let Err(err) = ctx
                                .tg
                                .send_photo_in_thread(
                                    chat_id,
                                    topic_id,
                                    jpg,
                                    "pc_screen.jpg",
                                    "{ veron // screen }",
                                )
                                .await
                            {
                                let _ = ctx
                                    .tg
                                    .send_html_in_thread(
                                        chat_id,
                                        topic_id,
                                        &format!(
                                            "{}\n\n<code>error</code> {}",
                                            hud_header("pc // screen"),
                                            escape_html(&err)
                                        ),
                                        None,
                                    )
                                    .await;
                            }
                        }
                        Err(err) => {
                            let _ = ctx
                                .tg
                                .send_html_in_thread(
                                    chat_id,
                                    topic_id,
                                    &format!(
                                        "{}\n\n<code>error</code> {}",
                                        hud_header("pc // screen"),
                                        escape_html(&err)
                                    ),
                                    None,
                                )
                                .await;
                        }
                    }
                    return;
                }
                "/veron" => {
                    let (st, sessions) = ctx.veron.fetch_dashboard().await;
                    let (html, kb) = ui::render_pc(lang, &st, sessions.as_deref(), None);
                    let _ = ctx
                        .tg
                        .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                        .await;
                    return;
                }
                "/clip" => {
                    if args.is_empty() {
                        let (html, kb) = match ctx.veron.get_clipboard().await {
                            Ok(clip) => ui::render_clipboard(lang, Some(&clip), None, false),
                            Err(err) => {
                                let note = format!(
                                    "<i>{}: {}</i>",
                                    tr(lang, "clipboard error", "ошибка буфера"),
                                    escape_html(&err)
                                );
                                ui::render_clipboard(lang, None, Some(&note), false)
                            }
                        };
                        let _ = ctx
                            .tg
                            .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                            .await;
                    } else {
                        let (html, kb) = match ctx.veron.set_clipboard(args).await {
                            Ok(()) => {
                                let note = format!(
                                    "<i>{}</i>",
                                    tr(lang, "copied to pc clipboard", "скопировано в буфер ПК")
                                );
                                ui::render_clipboard(lang, Some(args), Some(&note), false)
                            }
                            Err(err) => {
                                let note = format!(
                                    "<i>{}: {}</i>",
                                    tr(lang, "clipboard error", "ошибка буфера"),
                                    escape_html(&err)
                                );
                                ui::render_clipboard(lang, None, Some(&note), false)
                            }
                        };
                        let _ = ctx
                            .tg
                            .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                            .await;
                    }
                    return;
                }
                "/pc" => {
                    if args.is_empty() {
                        let (st, sessions) = ctx.veron.fetch_dashboard().await;
                        let (html, kb) = ui::render_pc(lang, &st, sessions.as_deref(), None);
                        let _ = ctx
                            .tg
                            .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                            .await;
                        return;
                    }
                    ctx.tg
                        .send_chat_action_in_thread(chat_id, topic_id, "typing")
                        .await;
                    match ctx.veron.exec_powershell(args, 25, None).await {
                        Ok(out) => {
                            let body = if out.trim().is_empty() {
                                format!(
                                    "{}\n\n<i>{}</i>",
                                    hud_header("pc // exec"),
                                    tr(lang, "(empty output)", "(пустой вывод)")
                                )
                            } else {
                                let snippet: String = out.chars().take(3500).collect();
                                format!(
                                    "{}\n\n<pre>{}</pre>",
                                    hud_header("pc // exec"),
                                    escape_html(&snippet)
                                )
                            };
                            let _ = ctx
                                .tg
                                .send_html_in_thread(chat_id, topic_id, &body, None)
                                .await;
                        }
                        Err(err) => {
                            let _ = ctx
                                .tg
                                .send_html_in_thread(
                                    chat_id,
                                    topic_id,
                                    &format!(
                                        "{}\n\n<code>error</code> {}",
                                        hud_header("pc // exec"),
                                        escape_html(&err)
                                    ),
                                    None,
                                )
                                .await;
                        }
                    }
                    return;
                }
                "/open" => {
                    if args.is_empty() {
                        let _ = ctx
                            .tg
                            .send_html_in_thread(
                                chat_id,
                                topic_id,
                                &format!(
                                    "{}\n\n<code>/open https://example.com</code>",
                                    hud_header("pc // open")
                                ),
                                None,
                            )
                            .await;
                        return;
                    }
                    let res = if crate::veron_client::is_http_url(args) {
                        ctx.veron
                            .open_url(args)
                            .await
                            .map(|_| tr(lang, "opened url", "ссылка открыта").to_string())
                    } else {
                        match crate::veron_client::build_safe_start_process_ps(args, "launched") {
                            Ok(ps) => ctx.veron.exec_powershell(&ps, 15, None).await,
                            Err(err) => Err(err),
                        }
                    };
                    match res {
                        Ok(msg_text) => {
                            let html = format!(
                                "{}\n\n▸ <code>{}</code>",
                                hud_header("pc // open"),
                                escape_html(msg_text.trim())
                            );
                            let _ = ctx
                                .tg
                                .send_html_in_thread(chat_id, topic_id, &html, None)
                                .await;
                        }
                        Err(err) => {
                            let html = format!(
                                "{}\n\n<code>error</code> {}",
                                hud_header("pc // open"),
                                escape_html(&err)
                            );
                            let _ = ctx
                                .tg
                                .send_html_in_thread(chat_id, topic_id, &html, None)
                                .await;
                        }
                    }
                    return;
                }
                "/note" => {
                    let candidate = if !args.is_empty() {
                        Some(args.to_string())
                    } else {
                        msg.reply_to_message
                            .as_deref()
                            .and_then(|r| r.text.as_deref().or(r.caption.as_deref()))
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                    };
                    if let Some(body) = candidate {
                        let add_res = {
                            let guard = ctx.notes.lock().unwrap_or_else(|e| e.into_inner());
                            guard.add(&body, NoteSource::Text)
                        };
                        match add_res {
                            Ok(note) => {
                                let (html, kb) = ui::render_note_saved(lang, &note);
                                let _ = ctx
                                    .tg
                                    .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                                    .await;
                            }
                            Err(err) => {
                                let html = format!(
                                    "{}\n\n<code>error</code> {}",
                                    hud_header("notes"),
                                    escape_html(&err)
                                );
                                let _ = ctx
                                    .tg
                                    .send_html_in_thread(chat_id, topic_id, &html, None)
                                    .await;
                            }
                        }
                    } else {
                        ctx.set_pending_input(chat_id, topic_id, Some(PendingInput::Note))
                            .await;
                        let notes = ctx.list_notes();
                        let (html, kb) = ui::render_notes(lang, &notes, 0, None, true);
                        let _ = ctx
                            .tg
                            .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                            .await;
                    }
                    return;
                }
                "/notes" => {
                    match parse_notes_args(args) {
                        NotesAction::List => {
                            let notes = ctx.list_notes();
                            let (html, kb) = ui::render_notes(lang, &notes, 0, None, false);
                            let _ = ctx
                                .tg
                                .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                                .await;
                        }
                        NotesAction::Search(query) => {
                            let matches = {
                                let guard = ctx.notes.lock().unwrap_or_else(|e| e.into_inner());
                                guard.search(query)
                            };
                            let (html, kb) =
                                ui::render_notes(lang, &matches, 0, Some(query), false);
                            let _ = ctx
                                .tg
                                .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                                .await;
                        }
                        NotesAction::Delete(id) => {
                            let deleted = {
                                let guard = ctx.notes.lock().unwrap_or_else(|e| e.into_inner());
                                guard.delete(id)
                            };
                            let notice = match deleted {
                                Ok(true) => {
                                    format!("<i>{} #{}</i>", tr(lang, "deleted", "удалена"), id)
                                }
                                Ok(false) => format!(
                                    "<i>{} #{} {}</i>",
                                    tr(lang, "note", "заметка"),
                                    id,
                                    tr(lang, "not found", "не найдена")
                                ),
                                Err(err) => {
                                    format!("<code>error</code> {}", escape_html(&err))
                                }
                            };
                            let notes = ctx.list_notes();
                            let (panel, kb) = ui::render_notes(lang, &notes, 0, None, false);
                            let html = format!("{}\n\n{}", panel, notice);
                            let _ = ctx
                                .tg
                                .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                                .await;
                        }
                        NotesAction::InvalidDelete(raw) => {
                            let html = format!(
                                "{}\n\n<code>error</code> {} '{}'. {}: <code>/notes del 3</code>",
                                hud_header("notes"),
                                tr(lang, "invalid note id", "неверный номер заметки"),
                                escape_html(raw),
                                tr(lang, "Example", "Пример")
                            );
                            let _ = ctx
                                .tg
                                .send_html_in_thread(chat_id, topic_id, &html, None)
                                .await;
                        }
                    }
                    return;
                }
                "/reminders" => {
                    let items = ctx.list_reminders();
                    let (html, kb) = ui::render_queue(lang, &items);
                    let _ = ctx
                        .tg
                        .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                        .await;
                    return;
                }
                "/remind" => {
                    if args.is_empty() {
                        let items = ctx.list_reminders();
                        let (html, kb) = ui::render_queue(lang, &items);
                        let _ = ctx
                            .tg
                            .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                            .await;
                        return;
                    }
                    match parse_reminder_spec(args) {
                        Ok((due, body)) => {
                            let add_res = {
                                let guard = ctx.reminders.lock().unwrap_or_else(|e| e.into_inner());
                                guard.add(chat_id, due, body.clone())
                            };
                            match add_res {
                                Ok(_) => {
                                    let local = due.with_timezone(&Local);
                                    let html = format!(
                                        "{}\n\n<code>{}</code> <code>{}</code>\n<code>{}</code> {}",
                                        hud_header(tr(
                                            lang,
                                            "queue // added",
                                            "очередь // добавлено"
                                        )),
                                        tr(lang, "due     ", "срок    "),
                                        local.format("%d.%m %H:%M"),
                                        tr(lang, "task    ", "задача  "),
                                        escape_html(&body)
                                    );
                                    let _ = ctx
                                        .tg
                                        .send_html_in_thread(chat_id, topic_id, &html, None)
                                        .await;
                                }
                                Err(err) => {
                                    let html = format!(
                                        "{}\n\n<code>error</code> {}",
                                        hud_header("queue"),
                                        escape_html(&err)
                                    );
                                    let _ = ctx
                                        .tg
                                        .send_html_in_thread(chat_id, topic_id, &html, None)
                                        .await;
                                }
                            }
                        }
                        Err(err) => {
                            let html = format!(
                                "{}\n\n<code>error</code> {}",
                                hud_header("queue"),
                                escape_html(&err)
                            );
                            let _ = ctx
                                .tg
                                .send_html_in_thread(chat_id, topic_id, &html, None)
                                .await;
                        }
                    }
                    return;
                }
                _ => {
                    // Unknown slash command: fall through to agent with --disable-slash-commands
                }
            }
        } else if let Some(pending) = ctx.take_pending_input(chat_id, topic_id).await {
            match pending {
                PendingInput::ThreadName => {
                    match ctx.state.switch_or_create_thread(chat_id, text) {
                        Ok((name, created)) => {
                            let verb = if created {
                                tr(lang, "created", "создан")
                            } else {
                                tr(lang, "switched", "переключено")
                            };
                            let active = ctx.state.get_active_thread(chat_id);
                            let list = ctx.state.list_named_threads(chat_id);
                            let (panel, kb) =
                                ui::render_threads(lang, &active, topic_id, &list, false);
                            let html =
                                format!("{}\n\n<i>{} → {}</i>", panel, verb, escape_html(&name));
                            let _ = ctx
                                .tg
                                .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                                .await;
                        }
                        Err(err) => {
                            let html = format!(
                                "{}\n\n<code>error</code> {}",
                                hud_header("threads"),
                                escape_html(&err)
                            );
                            let _ = ctx
                                .tg
                                .send_html_in_thread(chat_id, topic_id, &html, None)
                                .await;
                        }
                    }
                }
                PendingInput::Note => {
                    let add_res = {
                        let guard = ctx.notes.lock().unwrap_or_else(|e| e.into_inner());
                        guard.add(text, NoteSource::Text)
                    };
                    match add_res {
                        Ok(note) => {
                            let (html, kb) = ui::render_note_saved(lang, &note);
                            let _ = ctx
                                .tg
                                .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                                .await;
                        }
                        Err(err) => {
                            let html = format!(
                                "{}\n\n<code>error</code> {}",
                                hud_header("notes"),
                                escape_html(&err)
                            );
                            let _ = ctx
                                .tg
                                .send_html_in_thread(chat_id, topic_id, &html, None)
                                .await;
                        }
                    }
                }
                PendingInput::Clipboard => {
                    let (html, kb) = match ctx.veron.set_clipboard(text).await {
                        Ok(()) => {
                            let note = format!(
                                "<i>{}</i>",
                                tr(lang, "copied to pc clipboard", "скопировано в буфер ПК")
                            );
                            ui::render_clipboard(lang, Some(text), Some(&note), false)
                        }
                        Err(err) => {
                            let note = format!(
                                "<i>{}: {}</i>",
                                tr(lang, "clipboard error", "ошибка буфера"),
                                escape_html(&err)
                            );
                            ui::render_clipboard(lang, None, Some(&note), false)
                        }
                    };
                    let _ = ctx
                        .tg
                        .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                        .await;
                }
            }
            return;
        }
    }

    if has_voice || has_audio {
        let caption = text.to_string();
        handle_voice_or_audio_message(ctx, msg, caption).await;
        return;
    }

    if (has_photo || has_document) && msg.media_group_id.is_some() {
        if let Some(group_id) = msg.media_group_id.clone() {
            buffer_media_group_message(ctx, group_id, msg).await;
            return;
        }
    }

    let attachment = if has_attachment {
        ctx.tg
            .send_chat_action_in_thread(chat_id, topic_id, "typing")
            .await;
        match download_incoming_attachment(&ctx, &msg).await {
            Ok(att) => att,
            Err(err) => {
                let html = format!(
                    "{}\n\n<code>error</code> {}",
                    hud_header("media // error"),
                    escape_html(&err)
                );
                let _ = ctx
                    .tg
                    .send_html_in_thread(chat_id, topic_id, &html, None)
                    .await;
                return;
            }
        }
    } else {
        None
    };

    let reply_ctx = msg
        .reply_to_message
        .as_deref()
        .and_then(format_reply_context);
    let prompt = compose_agent_prompt(text, reply_ctx.as_deref(), attachment.as_ref());
    handle_agent_prompt(
        ctx,
        chat_id,
        topic_id,
        Some(user_msg_id),
        prompt,
        attachment.is_some(),
    )
    .await;
}

/// Buffers incoming Telegram album (`media_group_id`) items and flushes them as a single
/// combined agent turn after `MEDIA_GROUP_DEBOUNCE_MS` of quiet following the last item.
async fn buffer_media_group_message(ctx: Arc<DaemonContext>, group_id: String, msg: TgMessage) {
    let chat_id = msg.chat.id;
    let topic_id = msg.topic_id();
    let key = (chat_id, group_id);

    let (my_rev, is_first) = {
        let mut map = ctx.media_groups.lock().await;
        let entry = map.entry(key.clone()).or_insert_with(|| PendingMediaGroup {
            messages: Vec::new(),
            revision: 0,
        });
        let first = entry.messages.is_empty();
        entry.messages.push(msg);
        entry.revision = entry.revision.wrapping_add(1);
        (entry.revision, first)
    };

    if is_first {
        ctx.tg
            .send_chat_action_in_thread(chat_id, topic_id, "typing")
            .await;
    }

    sleep(Duration::from_millis(MEDIA_GROUP_DEBOUNCE_MS)).await;

    let messages = {
        let mut map = ctx.media_groups.lock().await;
        match map.get(&key) {
            Some(entry) if entry.revision == my_rev => {
                map.remove(&key).map(|e| e.messages).unwrap_or_default()
            }
            _ => return,
        }
    };

    if !messages.is_empty() {
        handle_media_group(ctx, messages).await;
    }
}

/// Sorts album messages by `message_id`, deduplicates, and extracts the combined caption
/// and optional `reply_to_message` context.
fn prepare_media_group(mut messages: Vec<TgMessage>) -> (Vec<TgMessage>, String, Option<String>) {
    messages.sort_by_key(|m| m.message_id);
    messages.dedup_by_key(|m| m.message_id);

    let mut captions: Vec<&str> = Vec::new();
    for m in &messages {
        if let Some(c) = m
            .caption
            .as_deref()
            .or(m.text.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            captions.push(c);
        }
    }
    let combined_caption = captions.join("\n");
    let reply_ctx = messages
        .iter()
        .find_map(|m| m.reply_to_message.as_deref().and_then(format_reply_context));

    (messages, combined_caption, reply_ctx)
}

async fn handle_media_group(ctx: Arc<DaemonContext>, raw_messages: Vec<TgMessage>) {
    let (messages, combined_caption, reply_ctx) = prepare_media_group(raw_messages);
    let Some(first) = messages.first() else {
        return;
    };
    let chat_id = first.chat.id;
    let topic_id = first.topic_id();
    let primary_msg_id = first.message_id;

    ctx.tg
        .send_chat_action_in_thread(chat_id, topic_id, "typing")
        .await;

    let mut attachments: Vec<SavedAttachment> = Vec::with_capacity(messages.len());
    let mut errors: Vec<String> = Vec::new();
    for msg in &messages {
        match download_incoming_attachment(&ctx, msg).await {
            Ok(Some(att)) => attachments.push(att),
            Ok(None) => {}
            Err(err) => {
                tracing::warn!(
                    "Failed to download album item message_id={}: {}",
                    msg.message_id,
                    err
                );
                errors.push(err);
            }
        }
    }

    if attachments.is_empty() && !errors.is_empty() {
        let html = format!(
            "{}\n\n<code>error</code> {}",
            hud_header("media // error"),
            escape_html(&errors.join("; "))
        );
        let _ = ctx
            .tg
            .send_html_in_thread(chat_id, topic_id, &html, None)
            .await;
        return;
    }

    let prompt = compose_agent_prompt_multi(&combined_caption, reply_ctx.as_deref(), &attachments);
    handle_agent_prompt(
        ctx,
        chat_id,
        topic_id,
        Some(primary_msg_id),
        prompt,
        !attachments.is_empty(),
    )
    .await;
}

fn effective_audio_limit(media_max_bytes: u64) -> u64 {
    if media_max_bytes == 0 {
        MAX_WHISPER_FILE_BYTES
    } else {
        media_max_bytes.min(MAX_WHISPER_FILE_BYTES)
    }
}

async fn handle_voice_or_audio_message(ctx: Arc<DaemonContext>, msg: TgMessage, caption: String) {
    let chat_id = msg.chat.id;
    let user_msg_id = msg.message_id;
    let topic_id = msg.topic_id();
    let lang = ctx.chat_lang(chat_id);

    let (file_id, file_size, duration, raw_filename, mime_type, is_voice_note) =
        if let Some(ref voice) = msg.voice {
            (
                voice.file_id.clone(),
                voice.file_size,
                voice.duration,
                None,
                voice.mime_type.clone(),
                true,
            )
        } else if let Some(ref audio) = msg.audio {
            (
                audio.file_id.clone(),
                audio.file_size,
                audio.duration,
                audio.file_name.clone(),
                audio.mime_type.clone(),
                false,
            )
        } else {
            return;
        };

    let kind_tag = if is_voice_note { "voice" } else { "audio" };
    let err_tag = if is_voice_note {
        "voice // error"
    } else {
        "audio // error"
    };

    if !ctx.groq.is_configured() {
        let html = format!(
            "{}\n\n<i>{}</i>",
            hud_header(kind_tag),
            tr(
                lang,
                "transcription unavailable — set GROQ_API_KEY in .env",
                "распознавание недоступно — задайте GROQ_API_KEY в .env"
            )
        );
        let _ = ctx
            .tg
            .send_html_in_thread(chat_id, topic_id, &html, None)
            .await;
        return;
    }

    let max_bytes = effective_audio_limit(ctx.cfg.media_policy().max_file_bytes);
    if let Some(size) = file_size {
        if size > max_bytes {
            let html = format!(
                "{}\n\n<code>error</code> {} ({} {}, {} {} {})",
                hud_header(err_tag),
                tr(lang, "Audio file too large", "Аудиофайл слишком большой"),
                size,
                tr(lang, "bytes", "байт"),
                tr(lang, "limit", "лимит"),
                max_bytes,
                tr(lang, "bytes", "байт")
            );
            let _ = ctx
                .tg
                .send_html_in_thread(chat_id, topic_id, &html, None)
                .await;
            return;
        }
    }

    ctx.tg
        .send_chat_action_in_thread(chat_id, topic_id, "typing")
        .await;
    ctx.tg
        .set_message_reaction(chat_id, user_msg_id, Some("🎙"))
        .await;

    let (bytes, meta) = match ctx.tg.download_file(&file_id, max_bytes).await {
        Ok(res) => res,
        Err(err) => {
            ctx.tg
                .set_message_reaction(chat_id, user_msg_id, None)
                .await;
            let html = format!(
                "{}\n\n<code>error</code> {}",
                hud_header(err_tag),
                escape_html(&err)
            );
            let _ = ctx
                .tg
                .send_html_in_thread(chat_id, topic_id, &html, None)
                .await;
            return;
        }
    };

    let filename = raw_filename.or(meta.file_path).unwrap_or_else(|| {
        if is_voice_note {
            "voice.ogg".to_string()
        } else {
            "audio.mp3".to_string()
        }
    });

    let transcript = match ctx
        .groq
        .transcribe_audio(bytes, &filename, mime_type.as_deref())
        .await
    {
        Ok(t) => t,
        Err(err) => {
            ctx.tg
                .set_message_reaction(chat_id, user_msg_id, None)
                .await;
            let html = format!(
                "{}\n\n<code>error</code> {}",
                hud_header(err_tag),
                escape_html(&err)
            );
            let _ = ctx
                .tg
                .send_html_in_thread(chat_id, topic_id, &html, None)
                .await;
            return;
        }
    };

    if transcript.trim().is_empty() {
        ctx.tg
            .set_message_reaction(chat_id, user_msg_id, None)
            .await;
        let html = format!(
            "{}\n\n<i>{}</i>",
            hud_header(kind_tag),
            tr(lang, "no speech detected", "речь не обнаружена")
        );
        let _ = ctx
            .tg
            .send_html_in_thread(chat_id, topic_id, &html, None)
            .await;
        return;
    }

    if ctx
        .take_pending_input_if(chat_id, topic_id, PendingInput::Note)
        .await
    {
        let combined = if caption.trim().is_empty() {
            transcript.trim().to_string()
        } else {
            format!("{}\n{}", caption.trim(), transcript.trim())
        };
        let add_res = {
            let guard = ctx.notes.lock().unwrap_or_else(|e| e.into_inner());
            guard.add(&combined, NoteSource::Voice)
        };
        ctx.tg
            .set_message_reaction(chat_id, user_msg_id, None)
            .await;
        match add_res {
            Ok(note) => {
                let (html, kb) = ui::render_note_saved(lang, &note);
                let _ = ctx
                    .tg
                    .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                    .await;
            }
            Err(err) => {
                let html = format!(
                    "{}\n\n<code>error</code> {}",
                    hud_header("notes"),
                    escape_html(&err)
                );
                let _ = ctx
                    .tg
                    .send_html_in_thread(chat_id, topic_id, &html, None)
                    .await;
            }
        }
        return;
    }

    let snippet: String = transcript.chars().take(3500).collect();
    let preview_html = format!(
        "{}\n\n<blockquote>{}</blockquote>",
        hud_header(kind_tag),
        escape_html(&snippet)
    );
    let _ = ctx
        .tg
        .send_html_in_thread(chat_id, topic_id, &preview_html, None)
        .await;

    let reply_ctx = msg
        .reply_to_message
        .as_deref()
        .and_then(format_reply_context);
    let prompt = compose_voice_prompt(
        &transcript,
        &caption,
        reply_ctx.as_deref(),
        is_voice_note,
        duration,
    );
    handle_agent_prompt(ctx, chat_id, topic_id, Some(user_msg_id), prompt, false).await;
}

async fn download_incoming_attachment(
    ctx: &DaemonContext,
    msg: &TgMessage,
) -> Result<Option<SavedAttachment>, String> {
    let policy = ctx.cfg.media_policy();
    let media_dir = ctx.cfg.media_dir();

    if let Some(photos) = msg.photo.as_deref() {
        if let Some(best) = select_best_photo(photos) {
            let (bytes, meta) = ctx
                .tg
                .download_file(&best.file_id, policy.max_file_bytes)
                .await?;
            let ext = infer_extension(meta.file_path.as_deref(), Some("image/jpeg"), ".jpg");
            let display_name = format!("photo{}", ext);
            let path =
                save_incoming_file(&media_dir, "photo", msg.message_id, &display_name, &bytes)?;
            let _ = cleanup_media_dir(&media_dir, &policy);
            return Ok(Some(SavedAttachment {
                kind: AttachmentKind::Photo,
                path,
                display_name,
                mime_type: Some("image/jpeg".to_string()),
                size_bytes: bytes.len(),
            }));
        }
    }

    if let Some(ref doc) = msg.document {
        if policy.max_file_bytes > 0 {
            if let Some(size) = doc.file_size {
                if size > policy.max_file_bytes {
                    return Err(format!(
                        "Attachment too large ({} bytes, limit {} bytes)",
                        size, policy.max_file_bytes
                    ));
                }
            }
        }
        let (bytes, meta) = ctx
            .tg
            .download_file(&doc.file_id, policy.max_file_bytes)
            .await?;
        let raw_name = doc
            .file_name
            .as_deref()
            .or_else(|| {
                meta.file_path
                    .as_deref()
                    .and_then(|p| std::path::Path::new(p).file_name())
                    .and_then(|n| n.to_str())
            })
            .unwrap_or("");
        let fallback_name = format!(
            "document{}",
            infer_extension(meta.file_path.as_deref(), doc.mime_type.as_deref(), ".bin")
        );
        let display_name = sanitize_filename(raw_name, &fallback_name);
        let path = save_incoming_file(&media_dir, "doc", msg.message_id, &display_name, &bytes)?;
        let _ = cleanup_media_dir(&media_dir, &policy);
        return Ok(Some(SavedAttachment {
            kind: AttachmentKind::Document,
            path,
            display_name,
            mime_type: doc.mime_type.clone(),
            size_bytes: bytes.len(),
        }));
    }

    Ok(None)
}

fn compose_agy_prompt_with_mind(
    mind: &MindStore,
    mind_enabled: bool,
    should_inject: bool,
    user_prompt: &str,
) -> String {
    if !mind_enabled || !should_inject {
        return user_prompt.to_string();
    }
    let instr = mind.instructions();
    let mem_ctx = mind.build_context(
        DEFAULT_MAX_MAIN_CHARS,
        DEFAULT_MAX_EPISODE_CHARS,
        DEFAULT_MAX_EPISODES,
    );
    let mut block = format!("[Runtime context: veron-mind\n{}", instr);
    if !mem_ctx.is_empty() {
        block.push_str("\n\n");
        block.push_str(&mem_ctx);
    }
    block.push_str("]\n\n");
    block.push_str(user_prompt);
    block
}

async fn handle_agent_prompt(
    ctx: Arc<DaemonContext>,
    chat_id: i64,
    topic_id: Option<i64>,
    user_msg_id: Option<i64>,
    prompt: String,
    has_attachment: bool,
) {
    let thread_key = ctx.state.resolve_thread_key(chat_id, topic_id);
    let lang = ctx.chat_lang(chat_id);
    let initial_engine = ctx.state.get_session(chat_id).engine;
    let use_groq =
        initial_engine == ChatEngine::Groq && ctx.groq.is_configured() && !has_attachment;

    if !use_groq && ctx.cfg.agy_bin.is_none() {
        let html = format!(
            "{}\n\n<i>{}</i>",
            hud_header("agent"),
            tr(
                lang,
                "bridge-only mode — set AGY_BIN in .env or use /help",
                "режим только-мост — задайте AGY_BIN в .env или откройте /help"
            )
        );
        let _ = ctx
            .tg
            .send_html_in_thread(chat_id, topic_id, &html, None)
            .await;
        return;
    }

    if let Err(exceeded) = ctx.usage.check_budget(ctx.cfg.agy_daily_token_limit) {
        let html = format!(
            "{}\n\n<code>{}</code> <code>{}</code> / <code>{}</code> {}\n<i>{}</i>",
            hud_header(tr(lang, "limits // exceeded", "лимиты // превышены")),
            tr(lang, "budget  ", "бюджет  "),
            format_tokens(exceeded.used),
            format_tokens(exceeded.limit),
            tr(lang, "reached", "исчерпан"),
            tr(
                lang,
                "raise or reset the daily limit in /limits",
                "поднимите или сбросьте дневной лимит в /limits"
            )
        );
        let kb = InlineKeyboard::new(vec![vec![InlineButton::new(
            strings(lang).btn_limits,
            "nav:limits",
        )]]);
        let _ = ctx
            .tg
            .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
            .await;
        return;
    }

    // Smooth concurrent message handling: if this thread already has an active request,
    // show a live queued HUD card and transition it seamlessly once the lock is acquired.
    let lock = ctx.thread_lock(chat_id, &thread_key).await;
    let mut queued_msg_id: Option<i64> = None;
    let _guard = match lock.try_lock() {
        Ok(guard) => {
            if let Some(mid) = user_msg_id {
                ctx.tg.set_message_reaction(chat_id, mid, Some("⚡")).await;
            }
            guard
        }
        Err(_) => {
            let pos = ctx.enter_queue(chat_id, &thread_key).await;
            if let Some(mid) = user_msg_id {
                ctx.tg.set_message_reaction(chat_id, mid, Some("👀")).await;
            }
            let (q_html, q_kb) = ui::render_queued_status(lang, &thread_key, pos);
            queued_msg_id = ctx
                .tg
                .send_html_in_thread(chat_id, topic_id, &q_html, Some(&q_kb))
                .await
                .ok()
                .filter(|&id| id > 0);
            let guard = lock.lock().await;
            ctx.leave_queue(chat_id, &thread_key).await;
            if let Some(mid) = user_msg_id {
                ctx.tg.set_message_reaction(chat_id, mid, Some("⚡")).await;
            }
            guard
        }
    };

    // Re-read session after acquiring lock in case user switched /mode while queued.
    let sess = ctx.state.get_session(chat_id);
    if sess.engine == ChatEngine::Groq && ctx.groq.is_configured() && !has_attachment {
        handle_groq_chat(
            ctx,
            chat_id,
            topic_id,
            &thread_key,
            user_msg_id,
            queued_msg_id,
            prompt,
        )
        .await;
        return;
    }

    let Some(ref agy_bin) = ctx.cfg.agy_bin else {
        if let Some(mid) = queued_msg_id {
            ctx.tg.delete_message(chat_id, mid).await;
        }
        if let Some(mid) = user_msg_id {
            ctx.tg.set_message_reaction(chat_id, mid, None).await;
        }
        let html = format!(
            "{}\n\n<i>{}</i>",
            hud_header("agent"),
            tr(
                lang,
                "bridge-only mode — set AGY_BIN in .env or use /help",
                "режим только-мост — задайте AGY_BIN в .env или откройте /help"
            )
        );
        let _ = ctx
            .tg
            .send_html_in_thread(chat_id, topic_id, &html, None)
            .await;
        return;
    };

    let conv_id = sess.thread_conversation_id(&thread_key).map(str::to_string);
    let effective_model = sess.model.or_else(|| ctx.cfg.agy_model.clone());
    let model_label = effective_model.as_deref().unwrap_or("default").to_string();
    let should_inject_mind = if ctx.cfg.mind_enabled {
        let mut injected = ctx.mind_injected_threads.lock().await;
        let first_in_session = injected.insert((chat_id, thread_key.clone()));
        conv_id.is_none() || first_in_session
    } else {
        false
    };
    let effective_prompt =
        compose_agy_prompt_with_mind(&ctx.mind, ctx.cfg.mind_enabled, should_inject_mind, &prompt);
    let req = AgyRequest {
        bin: agy_bin.clone(),
        workdir: ctx.cfg.agy_workdir.clone(),
        timeout_secs: ctx.usage.effective_timeout_secs(ctx.cfg.agy_timeout_secs),
        mode: ctx.cfg.agy_mode.clone(),
        effort: sess.effort.unwrap_or_else(|| ctx.cfg.agy_effort.clone()),
        model: effective_model,
        conversation_id: conv_id,
        prompt: effective_prompt,
    };

    let cancel = CancelHandle::new();
    {
        let mut map = ctx.active_cancels.lock().await;
        map.insert((chat_id, thread_key.clone()), cancel.clone());
    }

    // Try Bot API 9.3–10.5 native streaming drafts in private chats (`chat_id > 0`).
    // If Telegram rejects drafts, seamlessly fall back to legacy `editMessageText` HUD.
    let mut draft_id: Option<i64> = None;
    let mut status_msg_id: Option<i64> = None;

    if chat_id > 0 {
        let candidate_id = ctx.alloc_draft_id();
        {
            let mut dmap = ctx.draft_cancels.lock().await;
            dmap.insert((chat_id, candidate_id), cancel.clone());
        }
        match ctx
            .tg
            .send_message_draft(chat_id, topic_id, candidate_id, "", false, true, true)
            .await
        {
            Ok(()) => {
                if let Some(mid) = queued_msg_id {
                    ctx.tg.delete_message(chat_id, mid).await;
                }
                draft_id = Some(candidate_id);
            }
            Err(err) => {
                tracing::warn!(
                    "Native sendMessageDraft unavailable (chat_id={}), falling back to editMessageText: {}",
                    chat_id,
                    err
                );
                let mut dmap = ctx.draft_cancels.lock().await;
                dmap.remove(&(chat_id, candidate_id));
            }
        }
    }

    if draft_id.is_none() {
        let (init_html, init_kb) =
            ui::render_exec_progress(lang, &AgyProgress::Thinking { elapsed_secs: 0 });
        status_msg_id = if let Some(mid) = queued_msg_id {
            let _ = ctx
                .tg
                .edit_message_html(chat_id, mid, &init_html, Some(&init_kb))
                .await;
            Some(mid)
        } else {
            ctx.tg
                .send_html_in_thread(chat_id, topic_id, &init_html, Some(&init_kb))
                .await
                .ok()
                .filter(|&id| id > 0)
        };
    }

    let (progress_tx, mut progress_rx) = mpsc::unbounded_channel::<AgyProgress>();
    let progress_tg = ctx.tg.clone();
    let progress_task = tokio::spawn(async move {
        if let Some(did) = draft_id {
            let mut last_sent_at = Instant::now();
            let mut last_payload = String::new();
            let mut rich_draft_supported = true;

            while let Some(prog) = progress_rx.recv().await {
                let mut latest = prog;
                while let Ok(newer) = progress_rx.try_recv() {
                    latest = newer;
                }

                let throttle = Duration::from_millis(DRAFT_THROTTLE_MS);
                let elapsed = last_sent_at.elapsed();
                if elapsed < throttle {
                    sleep(throttle - elapsed).await;
                    while let Ok(newer) = progress_rx.try_recv() {
                        latest = newer;
                    }
                }

                match latest {
                    AgyProgress::Thinking { .. } => {
                        // Refresh native "Thinking..." draft periodically before 30s TTL
                        if last_payload.is_empty()
                            && last_sent_at.elapsed() >= Duration::from_secs(DRAFT_KEEPALIVE_SECS)
                        {
                            let _ = progress_tg
                                .send_message_draft(chat_id, topic_id, did, "", false, true, true)
                                .await;
                            last_sent_at = Instant::now();
                        }
                    }
                    AgyProgress::Step { elapsed_secs, step } => {
                        let html = format!("<i>▸ {} · {}s</i>", escape_html(&step), elapsed_secs);
                        if html != last_payload
                            && progress_tg
                                .send_message_draft(chat_id, topic_id, did, &html, true, true, true)
                                .await
                                .is_ok()
                        {
                            last_payload = html;
                            last_sent_at = Instant::now();
                        }
                    }
                    AgyProgress::Streaming { full_text, .. } => {
                        let (cleaned, _) = extract_inline_buttons(&full_text);
                        if cleaned.is_empty() || cleaned == last_payload {
                            continue;
                        }
                        let mut sent = false;
                        if rich_draft_supported && cleaned.chars().count() <= 28_000 {
                            let rich = markdown_to_rich_message(&cleaned);
                            if !rich.is_empty() {
                                match progress_tg
                                    .send_rich_message_draft(
                                        chat_id, topic_id, did, &rich, true, true,
                                    )
                                    .await
                                {
                                    Ok(()) => sent = true,
                                    Err(err) => {
                                        tracing::warn!(
                                            "sendRichMessageDraft failed, falling back to sendMessageDraft: {}",
                                            err
                                        );
                                        rich_draft_supported = false;
                                    }
                                }
                            }
                        }
                        if !sent {
                            let truncated: String = cleaned.chars().take(3900).collect();
                            let _ = progress_tg
                                .send_message_draft(
                                    chat_id, topic_id, did, &truncated, false, true, true,
                                )
                                .await;
                        }
                        last_payload = cleaned;
                        last_sent_at = Instant::now();
                    }
                }
            }
            return;
        }

        let Some(mid) = status_msg_id else {
            return;
        };
        let mut last_rendered = String::new();
        let mut last_edit_at = Instant::now() - Duration::from_secs(5);
        while let Some(prog) = progress_rx.recv().await {
            let mut latest = prog;
            while let Ok(newer) = progress_rx.try_recv() {
                latest = newer;
            }
            let min_gap = Duration::from_millis(FALLBACK_EDIT_THROTTLE_MS);
            if last_edit_at.elapsed() < min_gap {
                sleep(min_gap - last_edit_at.elapsed()).await;
                while let Ok(newer) = progress_rx.try_recv() {
                    latest = newer;
                }
            }
            let (html, kb) = ui::render_exec_progress(lang, &latest);
            if html != last_rendered {
                let _ = progress_tg
                    .edit_message_html(chat_id, mid, &html, Some(&kb))
                    .await;
                last_rendered = html;
                last_edit_at = Instant::now();
            }
        }
    });

    // Keep Telegram "typing..." indicator alive while agy runs
    let typing_tg = ctx.tg.clone();
    let typing_handle = tokio::spawn(async move {
        loop {
            typing_tg
                .send_chat_action_in_thread(chat_id, topic_id, "typing")
                .await;
            sleep(Duration::from_secs(4)).await;
        }
    });

    let result = run_agy_streaming(&req, cancel, Some(progress_tx)).await;

    typing_handle.abort();
    let _ = progress_task.await;
    {
        let mut map = ctx.active_cancels.lock().await;
        map.remove(&(chat_id, thread_key.clone()));
    }
    if let Some(did) = draft_id {
        let mut dmap = ctx.draft_cancels.lock().await;
        dmap.remove(&(chat_id, did));
    }
    if let Some(mid) = user_msg_id {
        ctx.tg.set_message_reaction(chat_id, mid, None).await;
    }

    match result {
        Ok(res) => {
            if let Some(new_cid) = res.conversation_id {
                if let Err(err) =
                    ctx.state
                        .set_thread_conversation_id(chat_id, &thread_key, new_cid, true)
                {
                    tracing::warn!("Failed to persist conversation_id: {}", err);
                }
            }

            if res.cancelled {
                let partial = res.response.trim();
                if draft_id.is_some() && !partial.is_empty() {
                    let preserved = format!(
                        "{}\n\n_⏹ {} {}s_",
                        partial,
                        tr(
                            lang,
                            "Generation stopped after",
                            "Генерация остановлена через"
                        ),
                        res.duration_secs
                    );
                    let _ = ctx
                        .tg
                        .send_rich_markdown_in_thread(chat_id, topic_id, &preserved, None)
                        .await;
                } else {
                    let html = format!(
                        "{}\n\n<i>{} {}s</i>",
                        hud_header(tr(lang, "aborted", "прервано")),
                        tr(lang, "aborted after", "прервано через"),
                        res.duration_secs
                    );
                    if let Some(mid) = status_msg_id {
                        let _ = ctx.tg.edit_message_html(chat_id, mid, &html, None).await;
                    } else {
                        let _ = ctx
                            .tg
                            .send_html_in_thread(chat_id, topic_id, &html, None)
                            .await;
                    }
                }
                return;
            }

            if res.usage.is_some() || !res.response.trim().is_empty() {
                let tok = res.usage.clone().unwrap_or_else(TokenUsage::default);
                if let Err(err) = ctx.usage.record_turn(&model_label, &tok, res.duration_secs) {
                    tracing::warn!("Failed to persist token usage: {}", err);
                }
            }

            if let Some(mid) = status_msg_id {
                ctx.tg.delete_message(chat_id, mid).await;
            }

            if !res.response.trim().is_empty() {
                let (cleaned, btns) = extract_inline_buttons(&res.response);
                let markup = if btns.is_empty() {
                    None
                } else {
                    let rows: Vec<Vec<InlineButton>> = btns
                        .chunks(2)
                        .map(|pair| {
                            pair.iter()
                                .map(|(label, val)| {
                                    InlineButton::new(label.clone(), format!("ans:{}", val))
                                })
                                .collect()
                        })
                        .collect();
                    Some(InlineKeyboard::new(rows))
                };
                let _ = ctx
                    .tg
                    .send_rich_markdown_in_thread(chat_id, topic_id, &cleaned, markup.as_ref())
                    .await;
            } else if !res.stderr.is_empty() {
                let tip = if req.conversation_id.is_some() {
                    tr(
                        lang,
                        "\n\n<i>tip: use /new to reset active thread</i>",
                        "\n\n<i>подсказка: используйте /new для сброса активного треда</i>",
                    )
                } else {
                    ""
                };
                let snippet: String = res.stderr.chars().take(2000).collect();
                let html = format!(
                    "{}\n\n<pre>{}</pre>{}",
                    hud_header("agent // error"),
                    escape_html(&snippet),
                    tip
                );
                let _ = ctx
                    .tg
                    .send_html_in_thread(chat_id, topic_id, &html, None)
                    .await;
            } else {
                let code = res
                    .exit_code
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "unknown".to_string());
                let html = format!(
                    "{}\n\n<i>{} (exit {})</i>",
                    hud_header("agent"),
                    tr(lang, "no output", "нет вывода"),
                    escape_html(&code)
                );
                let _ = ctx
                    .tg
                    .send_html_in_thread(chat_id, topic_id, &html, None)
                    .await;
            }
        }
        Err(err) => {
            if let Some(mid) = status_msg_id {
                ctx.tg.delete_message(chat_id, mid).await;
            }
            let html = format!(
                "{}\n\n<code>error</code> {}",
                hud_header("agent // error"),
                escape_html(&err)
            );
            let _ = ctx
                .tg
                .send_html_in_thread(chat_id, topic_id, &html, None)
                .await;
        }
    }
}

async fn handle_groq_chat(
    ctx: Arc<DaemonContext>,
    chat_id: i64,
    topic_id: Option<i64>,
    thread_key: &str,
    user_msg_id: Option<i64>,
    queued_msg_id: Option<i64>,
    prompt: String,
) {
    let lang = ctx.chat_lang(chat_id);
    if let Some(mid) = queued_msg_id {
        ctx.tg.delete_message(chat_id, mid).await;
    }

    let typing_tg = ctx.tg.clone();
    let typing_handle = tokio::spawn(async move {
        loop {
            typing_tg
                .send_chat_action_in_thread(chat_id, topic_id, "typing")
                .await;
            sleep(Duration::from_secs(4)).await;
        }
    });

    let mut messages = Vec::with_capacity(MAX_GROQ_HISTORY_MESSAGES + 2);
    messages.push(ChatMessage::system(GROQ_FAST_SYSTEM_PROMPT));
    messages.extend(ctx.groq_history_snapshot(chat_id, thread_key).await);
    messages.push(ChatMessage::user(prompt.clone()));

    let started = Instant::now();
    let res = ctx.groq.chat_completion(&messages, None).await;
    let elapsed_secs = started.elapsed().as_secs();

    typing_handle.abort();
    if let Some(mid) = user_msg_id {
        ctx.tg.set_message_reaction(chat_id, mid, None).await;
    }

    match res {
        Ok(reply) => {
            ctx.push_groq_turn(chat_id, thread_key, prompt, reply.content.clone())
                .await;
            let tok = TokenUsage {
                input_tokens: reply.prompt_tokens,
                output_tokens: reply.completion_tokens,
                thinking_tokens: 0,
                cache_read_tokens: 0,
                total_tokens: reply.total_tokens,
            };
            let model_label = format!("groq/{}", reply.model);
            if let Err(err) = ctx.usage.record_turn(&model_label, &tok, elapsed_secs) {
                tracing::warn!("Failed to persist Groq token usage: {}", err);
            }
            let _ = ctx
                .tg
                .send_rich_markdown_in_thread(chat_id, topic_id, &reply.content, None)
                .await;
        }
        Err(err) => {
            let html = format!(
                "{}\n\n<code>error</code> {}\n<i>{}</i>",
                hud_header("groq // error"),
                escape_html(&err),
                tr(
                    lang,
                    "tip: switch back to full agent with /mode agy",
                    "подсказка: вернитесь к полному агенту командой /mode agy"
                )
            );
            let kb = InlineKeyboard::new(vec![vec![InlineButton::new(
                tr(lang, "switch → AGY", "переключить → AGY"),
                "mode:set:agy",
            )]]);
            let _ = ctx
                .tg
                .send_html_in_thread(chat_id, topic_id, &html, Some(&kb))
                .await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_command_strips_bot_mention_and_splits_args() {
        assert_eq!(
            parse_command("/new@VeronBridgeBot"),
            Some(("/new".to_string(), ""))
        );
        assert_eq!(
            parse_command("/PC@MyBot Get-Date"),
            Some(("/pc".to_string(), "Get-Date"))
        );
        assert_eq!(parse_command("hello"), None);
    }

    #[test]
    fn effective_audio_limit_caps_to_groq_whisper_maximum() {
        assert_eq!(effective_audio_limit(0), MAX_WHISPER_FILE_BYTES);
        assert_eq!(effective_audio_limit(10 * 1024 * 1024), 10 * 1024 * 1024);
        assert_eq!(
            effective_audio_limit(50 * 1024 * 1024),
            MAX_WHISPER_FILE_BYTES
        );
    }

    #[test]
    fn parse_threads_args_routes_subcommands() {
        assert_eq!(parse_threads_args(""), ThreadsAction::Show);
        assert_eq!(parse_threads_args("list"), ThreadsAction::Show);
        assert_eq!(parse_threads_args("dev"), ThreadsAction::Switch("dev"));
        assert_eq!(
            parse_threads_args("new backend api"),
            ThreadsAction::Switch("backend api")
        );
        assert_eq!(parse_threads_args("reset"), ThreadsAction::Reset(None));
        assert_eq!(
            parse_threads_args("reset dev"),
            ThreadsAction::Reset(Some("dev"))
        );
        assert_eq!(parse_threads_args("del dev"), ThreadsAction::Delete("dev"));
        assert_eq!(
            parse_threads_args("rm old-branch"),
            ThreadsAction::Delete("old-branch")
        );
    }

    #[test]
    fn parse_limits_args_routes_subcommands() {
        assert_eq!(parse_limits_args(""), LimitsAction::Show);
        assert_eq!(parse_limits_args("reset"), LimitsAction::Reset);
        assert_eq!(
            parse_limits_args("timeout 300"),
            LimitsAction::SetTimeout("300")
        );
        assert_eq!(
            parse_limits_args("budget 2M"),
            LimitsAction::SetBudget("2M")
        );
        assert_eq!(
            parse_limits_args("limit off"),
            LimitsAction::SetBudget("off")
        );
    }

    #[test]
    fn parse_notes_args_routes_list_search_and_delete() {
        assert_eq!(parse_notes_args(""), NotesAction::List);
        assert_eq!(parse_notes_args("list"), NotesAction::List);
        assert_eq!(parse_notes_args("ls"), NotesAction::List);
        assert_eq!(
            parse_notes_args("search rust tokio"),
            NotesAction::Search("rust tokio")
        );
        assert_eq!(parse_notes_args("deploy"), NotesAction::Search("deploy"));
        assert_eq!(parse_notes_args("del 7"), NotesAction::Delete(7));
        assert_eq!(parse_notes_args("rm #12"), NotesAction::Delete(12));
        assert_eq!(
            parse_notes_args("delete abc"),
            NotesAction::InvalidDelete("abc")
        );
        assert_eq!(parse_notes_args("del"), NotesAction::InvalidDelete(""));
    }

    #[test]
    fn parse_mode_args_handles_toggle_status_and_explicit_engines() {
        assert_eq!(parse_mode_args(""), ModeAction::Toggle);
        assert_eq!(parse_mode_args("status"), ModeAction::Status);
        assert_eq!(parse_mode_args("SHOW"), ModeAction::Status);
        assert_eq!(parse_mode_args("agy"), ModeAction::Set(ChatEngine::Agy));
        assert_eq!(parse_mode_args("agent"), ModeAction::Set(ChatEngine::Agy));
        assert_eq!(parse_mode_args("groq"), ModeAction::Set(ChatEngine::Groq));
        assert_eq!(parse_mode_args("fast"), ModeAction::Set(ChatEngine::Groq));
        assert_eq!(parse_mode_args("bogus"), ModeAction::Invalid("bogus"));
    }

    #[test]
    fn parse_snooze_callback_splits_preset_and_key() {
        assert_eq!(
            parse_snooze_callback("15m:abcdef12-345"),
            Some(("15m", "abcdef12-345"))
        );
        assert_eq!(
            parse_snooze_callback("tom10:abc:extra"),
            Some(("tom10", "abc:extra"))
        );
        assert_eq!(parse_snooze_callback("15m:"), None);
        assert_eq!(parse_snooze_callback(":abc"), None);
        assert_eq!(parse_snooze_callback("badformat"), None);
    }

    #[test]
    fn bot_commands_are_valid_and_match_help_panel() {
        for lang in [BotLang::En, BotLang::Ru] {
            for topics_enabled in [false, true] {
                let mut seen = std::collections::HashSet::new();
                let (help_html, _) = ui::render_help(lang, topics_enabled);
                let cmds = i18n::bot_commands(lang, topics_enabled);
                for (cmd, desc) in cmds {
                    assert!(
                        !cmd.is_empty() && cmd.len() <= 32,
                        "invalid command length: {}",
                        cmd
                    );
                    assert!(
                        cmd.chars()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
                        "invalid Telegram command characters: {}",
                        cmd
                    );
                    assert!(
                        !desc.trim().is_empty() && desc.chars().count() <= 256,
                        "invalid command description for /{}",
                        cmd
                    );
                    assert!(
                        seen.insert(cmd),
                        "duplicate command in bot_commands: {}",
                        cmd
                    );
                    if cmd != "help" {
                        let slash = format!("/{}", cmd);
                        assert!(
                            help_html.contains(&slash),
                            "help panel ({:?}, topics={}) missing command {}",
                            lang,
                            topics_enabled,
                            slash
                        );
                    }
                }
                assert_eq!(seen.contains("topic"), topics_enabled);
                assert!(seen.contains("lang"));
            }
        }
    }

    #[test]
    fn prepare_media_group_sorts_dedups_and_merges_captions() {
        use crate::telegram::{TgChat, TgPhotoSize, TgUser};

        let make_album_msg = |id: i64, caption: Option<&str>| TgMessage {
            message_id: id,
            message_thread_id: None,
            is_topic_message: false,
            from: Some(TgUser {
                id: 7,
                is_bot: false,
                first_name: Some("Alice".into()),
                last_name: None,
                username: None,
            }),
            chat: TgChat { id: 7 },
            text: None,
            caption: caption.map(String::from),
            media_group_id: Some("grp_1".into()),
            photo: Some(vec![TgPhotoSize {
                file_id: format!("f_{}", id),
                file_unique_id: format!("u_{}", id),
                width: 1280,
                height: 720,
                file_size: Some(42_000),
            }]),
            document: None,
            voice: None,
            audio: None,
            reply_to_message: None,
        };

        // Out-of-order + duplicate message_id
        let raw = vec![
            make_album_msg(102, None),
            make_album_msg(101, Some("Compare these screenshots")),
            make_album_msg(102, None),
            make_album_msg(103, Some("Focus on the error box")),
        ];
        let (ordered, caption, reply) = prepare_media_group(raw);
        let ids: Vec<i64> = ordered.iter().map(|m| m.message_id).collect();
        assert_eq!(ids, vec![101, 102, 103]);
        assert_eq!(caption, "Compare these screenshots\nFocus on the error box");
        assert!(reply.is_none());
    }

    #[test]
    fn compose_agy_prompt_with_mind_injects_and_respects_flags() {
        let dir = std::env::temp_dir().join(format!("vb_daemon_mind_{}", uuid::Uuid::new_v4()));
        let store = MindStore::new(dir.clone());
        store.ensure_files().unwrap();
        std::fs::write(store.memory_file(), "# Memory\n- 2026-05-01 Likes Rust").unwrap();

        let injected = compose_agy_prompt_with_mind(&store, true, true, "Hello agent");
        assert!(injected.starts_with("[Runtime context: veron-mind\n"));
        assert!(injected.contains("Long-term cross-session memory:"));
        assert!(injected.contains("Likes Rust"));
        assert!(injected.ends_with("]\n\nHello agent"));

        // Disabled flag leaves prompt untouched
        let disabled = compose_agy_prompt_with_mind(&store, false, true, "Hello agent");
        assert_eq!(disabled, "Hello agent");

        // Subsequent turn with should_inject=false leaves prompt untouched
        let skipped = compose_agy_prompt_with_mind(&store, true, false, "Hello agent");
        assert_eq!(skipped, "Hello agent");

        let _ = std::fs::remove_dir_all(dir);
    }
}
