use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum BotLang {
    #[default]
    En,
    Ru,
}

impl BotLang {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "en" | "eng" | "english" | "англ" | "английский" => Some(BotLang::En),
            "ru" | "rus" | "russian" | "рус" | "русский" => Some(BotLang::Ru),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            BotLang::En => "en",
            BotLang::Ru => "ru",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            BotLang::En => "EN",
            BotLang::Ru => "RU",
        }
    }

    pub fn native_name(self) -> &'static str {
        match self {
            BotLang::En => "English",
            BotLang::Ru => "Русский",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            BotLang::En => BotLang::Ru,
            BotLang::Ru => BotLang::En,
        }
    }
}

/// Zero-allocation bilingual selector for inline text and formatted strings.
#[inline]
pub fn tr(lang: BotLang, en: &'static str, ru: &'static str) -> &'static str {
    match lang {
        BotLang::En => en,
        BotLang::Ru => ru,
    }
}

/// Compile-time checked UI string catalog for Veron Bridge Telegram panels.
pub struct Strings {
    // Common status & navigation
    pub status_online: &'static str,
    pub status_auth_required: &'static str,
    pub status_unauthorized: &'static str,
    pub status_offline: &'static str,
    pub btn_agent: &'static str,
    pub btn_pc: &'static str,
    pub btn_notes: &'static str,
    pub btn_limits: &'static str,
    pub btn_queue: &'static str,
    pub btn_threads: &'static str,
    pub btn_models: &'static str,
    pub btn_console: &'static str,
    pub btn_back_console: &'static str,
    pub btn_back_agent: &'static str,
    pub btn_back_pc: &'static str,
    pub btn_sync: &'static str,
    pub btn_retry: &'static str,
    pub btn_prev: &'static str,
    pub btn_next: &'static str,
    pub btn_cancel: &'static str,
    pub btn_abort: &'static str,
    pub btn_abort_active: &'static str,
    pub default_label: &'static str,
    pub none_label: &'static str,
    pub fresh_label: &'static str,
    pub new_label: &'static str,

    // Console panel
    pub reminders_word: &'static str,
    pub notes_word: &'static str,
    pub note_prefix: &'static str,

    // Agent panel
    pub agy_btn_label: &'static str,
    pub groq_btn_label: &'static str,
    pub groq_no_key_label: &'static str,
    pub btn_new_session: &'static str,

    // Mode panel
    pub mode_agy_desc: &'static str,
    pub mode_groq_desc: &'static str,
    pub mode_groq_ready: &'static str,
    pub mode_groq_missing: &'static str,
    pub mode_files_hint: &'static str,

    // Limits panel
    pub unlimited_label: &'static str,
    pub turns_word: &'static str,
    pub tok_word: &'static str,
    pub models_today_title: &'static str,
    pub btn_reset: &'static str,

    // Threads panel
    pub isolated_tag: &'static str,
    pub threads_awaiting_hint: &'static str,
    pub threads_cmd_hint: &'static str,
    pub btn_cancel_new_thread: &'static str,
    pub btn_new_thread: &'static str,
    pub btn_reset_active: &'static str,
    pub btn_delete_prefix: &'static str,

    // Models panel
    pub available_word: &'static str,

    // PC & clipboard panels
    pub active_total_fmt_active: &'static str,
    pub active_total_fmt_total: &'static str,
    pub no_active_sessions: &'static str,
    pub more_sessions_word: &'static str,
    pub btn_screen: &'static str,
    pub btn_sessions: &'static str,
    pub btn_read_clip: &'static str,
    pub btn_set_clip: &'static str,
    pub btn_read_clip_icon: &'static str,
    pub btn_set_clip_icon: &'static str,
    pub clip_empty: &'static str,
    pub clip_truncated_word: &'static str,
    pub clip_chars_total_word: &'static str,
    pub clip_awaiting_hint: &'static str,
    pub clip_cmd_hint: &'static str,

    // Queue & reminders
    pub queue_empty: &'static str,
    pub remind_cmd_example: &'static str,
    pub btn_snooze_15m: &'static str,
    pub btn_snooze_1h: &'static str,
    pub btn_snooze_tom10: &'static str,
    pub btn_done: &'static str,

    // Notes
    pub matches_word: &'static str,
    pub page_word: &'static str,
    pub notes_no_matches: &'static str,
    pub notes_empty: &'static str,
    pub notes_awaiting_hint: &'static str,
    pub btn_clear_filter: &'static str,
    pub btn_new_note: &'static str,
    pub btn_new_short: &'static str,
    pub badge_voice: &'static str,
    pub badge_text: &'static str,

    // Execution & queue status
    pub exec_thinking: &'static str,
    pub exec_streaming: &'static str,
    pub queued_waiting: &'static str,
    pub queued_auto_hint: &'static str,

    // Widget
    pub widget_sessions_word: &'static str,
    pub widget_tunnel_closed: &'static str,
    pub widget_gb_free: &'static str,
}

pub const EN: Strings = Strings {
    status_online: "● online",
    status_auth_required: "◐ auth required",
    status_unauthorized: "◐ unauthorized",
    status_offline: "○ offline",
    btn_agent: "{ agent }",
    btn_pc: "{ pc }",
    btn_notes: "{ notes }",
    btn_limits: "{ limits }",
    btn_queue: "{ queue }",
    btn_threads: "{ threads }",
    btn_models: "{ models }",
    btn_console: "{ console }",
    btn_back_console: "← console",
    btn_back_agent: "← agent",
    btn_back_pc: "← pc",
    btn_sync: "↻ sync",
    btn_retry: "↻ retry",
    btn_prev: "‹ prev",
    btn_next: "next ›",
    btn_cancel: "× cancel",
    btn_abort: "× abort",
    btn_abort_active: "× abort active",
    default_label: "default",
    none_label: "none",
    fresh_label: "fresh",
    new_label: "new",

    reminders_word: "reminders",
    notes_word: "notes",
    note_prefix: "note",

    agy_btn_label: "AGY (agent)",
    groq_btn_label: "GROQ (fast)",
    groq_no_key_label: "GROQ (no key)",
    btn_new_session: "new session",

    mode_agy_desc: "full agent",
    mode_groq_desc: "fast chat",
    mode_groq_ready: "ready",
    mode_groq_missing: "not configured (set <code>GROQ_API_KEY</code>)",
    mode_files_hint: "<i>files &amp; images automatically route to AGY</i>",

    unlimited_label: "unlimited",
    turns_word: "turns",
    tok_word: "tok",
    models_today_title: "<b>models today</b>",
    btn_reset: "× reset",

    isolated_tag: "isolated",
    threads_awaiting_hint: "<i>send a new thread name in your next message (e.g. dev, work)</i>",
    threads_cmd_hint:
        "<code>/threads &lt;name&gt;</code> switch/create · <code>/threads del &lt;name&gt;</code>",
    btn_cancel_new_thread: "× cancel new",
    btn_new_thread: "+ new thread",
    btn_reset_active: "reset active",
    btn_delete_prefix: "× delete",

    available_word: "available",

    active_total_fmt_active: "active",
    active_total_fmt_total: "total",
    no_active_sessions: "<i>no active terminal sessions</i>",
    more_sessions_word: "more sessions",
    btn_screen: "screen",
    btn_sessions: "sessions",
    btn_read_clip: "read clip",
    btn_set_clip: "set clip",
    btn_read_clip_icon: "↻ read",
    btn_set_clip_icon: "✎ set clip",
    clip_empty: "<i>clipboard is empty</i>",
    clip_truncated_word: "truncated",
    clip_chars_total_word: "chars total",
    clip_awaiting_hint: "<i>send text in your next message to copy to pc clipboard…</i>",
    clip_cmd_hint: "<code>/clip text to copy</code>",

    queue_empty: "<i>queue is empty</i>",
    remind_cmd_example: "<code>/remind 30m check build</code>",
    btn_snooze_15m: "⏰ +15m",
    btn_snooze_1h: "⏰ +1h",
    btn_snooze_tom10: "🌅 Tomorrow 10:00",
    btn_done: "✓ done",

    matches_word: "matches",
    page_word: "page",
    notes_no_matches: "<i>no notes match your search</i>",
    notes_empty: "<i>no notes yet</i>",
    notes_awaiting_hint: "<i>send text or voice message to save as a note</i>",
    btn_clear_filter: "× clear filter",
    btn_new_note: "+ new note",
    btn_new_short: "+ new",
    badge_voice: "🎙 voice",
    badge_text: "✎ text",

    exec_thinking: "thinking",
    exec_streaming: "streaming",
    queued_waiting: "waiting in queue",
    queued_auto_hint: "<i>will start automatically once the active request finishes</i>",

    widget_sessions_word: "session(s)",
    widget_tunnel_closed: "reverse tunnel closed",
    widget_gb_free: "GB free",
};

pub const RU: Strings = Strings {
    status_online: "● онлайн",
    status_auth_required: "◐ нужна авторизация",
    status_unauthorized: "◐ нет доступа",
    status_offline: "○ офлайн",
    btn_agent: "{ агент }",
    btn_pc: "{ пк }",
    btn_notes: "{ заметки }",
    btn_limits: "{ лимиты }",
    btn_queue: "{ очередь }",
    btn_threads: "{ треды }",
    btn_models: "{ модели }",
    btn_console: "{ консоль }",
    btn_back_console: "← консоль",
    btn_back_agent: "← агент",
    btn_back_pc: "← пк",
    btn_sync: "↻ обновить",
    btn_retry: "↻ повтор",
    btn_prev: "‹ назад",
    btn_next: "далее ›",
    btn_cancel: "× отмена",
    btn_abort: "× стоп",
    btn_abort_active: "× стоп активный",
    default_label: "по умолчанию",
    none_label: "нет",
    fresh_label: "новый",
    new_label: "новая",

    reminders_word: "напомин.",
    notes_word: "заметок",
    note_prefix: "заметка",

    agy_btn_label: "AGY (агент)",
    groq_btn_label: "GROQ (быстро)",
    groq_no_key_label: "GROQ (нет ключа)",
    btn_new_session: "новая сессия",

    mode_agy_desc: "полный агент",
    mode_groq_desc: "быстрый чат",
    mode_groq_ready: "готов",
    mode_groq_missing: "не настроен (задай <code>GROQ_API_KEY</code>)",
    mode_files_hint: "<i>файлы и картинки автоматически идут через AGY</i>",

    unlimited_label: "без лимита",
    turns_word: "ходов",
    tok_word: "ток",
    models_today_title: "<b>модели сегодня</b>",
    btn_reset: "× сброс",

    isolated_tag: "изолирован",
    threads_awaiting_hint: "<i>отправь имя нового треда следующим сообщением (напр. dev, work)</i>",
    threads_cmd_hint: "<code>/threads &lt;имя&gt;</code> переключить/создать · <code>/threads del &lt;имя&gt;</code>",
    btn_cancel_new_thread: "× отмена",
    btn_new_thread: "+ новый тред",
    btn_reset_active: "сбросить активный",
    btn_delete_prefix: "× удалить",

    available_word: "доступно",

    active_total_fmt_active: "актив.",
    active_total_fmt_total: "всего",
    no_active_sessions: "<i>нет активных терминальных сессий</i>",
    more_sessions_word: "ещё сессий",
    btn_screen: "экран",
    btn_sessions: "сессии",
    btn_read_clip: "читать буфер",
    btn_set_clip: "в буфер",
    btn_read_clip_icon: "↻ прочитать",
    btn_set_clip_icon: "✎ записать",
    clip_empty: "<i>буфер обмена пуст</i>",
    clip_truncated_word: "обрезано",
    clip_chars_total_word: "симв. всего",
    clip_awaiting_hint: "<i>отправь текст следующим сообщением — скопирую в буфер ПК…</i>",
    clip_cmd_hint: "<code>/clip текст для копирования</code>",

    queue_empty: "<i>очередь пуста</i>",
    remind_cmd_example: "<code>/remind 30m проверить сборку</code>",
    btn_snooze_15m: "⏰ +15м",
    btn_snooze_1h: "⏰ +1ч",
    btn_snooze_tom10: "🌅 Завтра 10:00",
    btn_done: "✓ готово",

    matches_word: "совпадений",
    page_word: "стр.",
    notes_no_matches: "<i>по запросу заметок не найдено</i>",
    notes_empty: "<i>заметок пока нет</i>",
    notes_awaiting_hint: "<i>отправь текст или голосовое — сохраню в заметки</i>",
    btn_clear_filter: "× сбросить фильтр",
    btn_new_note: "+ заметка",
    btn_new_short: "+ новая",
    badge_voice: "🎙 голос",
    badge_text: "✎ текст",

    exec_thinking: "думаю",
    exec_streaming: "отвечаю",
    queued_waiting: "в очереди",
    queued_auto_hint: "<i>запустится автоматически после завершения текущего запроса</i>",

    widget_sessions_word: "сессий",
    widget_tunnel_closed: "обратный туннель закрыт",
    widget_gb_free: "ГБ свободно",
};

#[inline]
pub fn strings(lang: BotLang) -> &'static Strings {
    match lang {
        BotLang::En => &EN,
        BotLang::Ru => &RU,
    }
}

pub fn bot_commands(lang: BotLang, topics_enabled: bool) -> Vec<(&'static str, &'static str)> {
    let mut cmds: Vec<(&'static str, &'static str)> = match lang {
        BotLang::En => vec![
            ("status", "Console hub + VPS telemetry"),
            ("mode", "Switch chat engine (AGY / GROQ)"),
            ("lang", "Switch bot interface language (EN / RU)"),
            ("limits", "Token usage, daily budget & timeout"),
            ("threads", "Switch or create dialog threads"),
            ("new", "Reset active thread session"),
            ("cancel", "Abort active agent request"),
            ("model", "Show or switch agent model"),
            ("effort", "Switch effort (low / medium / high)"),
            ("veron", "Veron PC dashboard (tunnel, sessions, clip)"),
            ("clip", "Read or set Windows PC clipboard"),
            ("screen", "Live Windows PC screenshot"),
            ("pc", "Run PowerShell on Windows PC"),
            ("open", "Open URL or app on Windows PC"),
            ("note", "Save a text or voice note"),
            ("notes", "Browse, search, or delete notes"),
            ("remind", "Schedule reminder (e.g. 30m check build)"),
            ("reminders", "Open reminders queue"),
            ("help", "Command reference"),
        ],
        BotLang::Ru => vec![
            ("status", "Консоль + телеметрия VPS"),
            ("mode", "Переключить движок (AGY / GROQ)"),
            ("lang", "Язык интерфейса бота (RU / EN)"),
            ("limits", "Токены, дневной лимит и таймаут"),
            ("threads", "Переключить или создать тред"),
            ("new", "Сбросить текущую сессию"),
            ("cancel", "Остановить текущий запрос агента"),
            ("model", "Показать или сменить модель"),
            ("effort", "Уровень размышлений (low / medium / high)"),
            ("veron", "Панель ПК (туннель, сессии, буфер)"),
            ("clip", "Прочитать или записать буфер ПК"),
            ("screen", "Скриншот экрана Windows ПК"),
            ("pc", "Выполнить PowerShell на Windows ПК"),
            ("open", "Открыть URL или программу на ПК"),
            ("note", "Сохранить текстовую или голосовую заметку"),
            ("notes", "Просмотр, поиск и удаление заметок"),
            ("remind", "Напоминание (напр. 30m проверить сборку)"),
            ("reminders", "Очередь напоминаний"),
            ("help", "Справка по командам"),
        ],
    };

    if topics_enabled {
        let desc = match lang {
            BotLang::En => "Create a private-chat forum topic",
            BotLang::Ru => "Создать топик-ветку в чате",
        };
        cmds.insert(5, ("topic", desc));
    }
    cmds
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_toggles_bot_lang() {
        assert_eq!(BotLang::parse("ru"), Some(BotLang::Ru));
        assert_eq!(BotLang::parse("Russian"), Some(BotLang::Ru));
        assert_eq!(BotLang::parse("en"), Some(BotLang::En));
        assert_eq!(BotLang::parse("English"), Some(BotLang::En));
        assert_eq!(BotLang::parse("de"), None);
        assert_eq!(BotLang::En.toggle(), BotLang::Ru);
        assert_eq!(BotLang::Ru.toggle(), BotLang::En);
    }

    #[test]
    fn bot_commands_hides_topic_when_disabled() {
        let without = bot_commands(BotLang::Ru, false);
        assert!(!without.iter().any(|(c, _)| *c == "topic"));
        assert!(without.iter().any(|(c, _)| *c == "lang"));

        let with = bot_commands(BotLang::En, true);
        assert!(with.iter().any(|(c, _)| *c == "topic"));
    }
}
