//! Veron netrunner-styled Telegram panels and inline keyboards (EN / RU).
//! Design principles: generous whitespace, curly-brace headers, monospace telemetry,
//! minimal glyphs, compact top-level navigation with secondary actions nested inside.

use crate::agy::{AgyModelInfo, AgyProgress};
use crate::config::BridgeConfig;
use crate::format::{escape_html, format_duration_short, hud_header};
use crate::i18n::{strings, tr, BotLang};
use crate::notes::{Note, NoteSource};
use crate::reminders::Reminder;
use crate::state::{ChatEngine, ChatSession, ThreadSummary, DEFAULT_THREAD};
use crate::telegram::{InlineButton, InlineKeyboard};
use crate::telemetry::VpsTelemetry;
use crate::usage::{format_tokens, DailyUsage};
use crate::veron_client::{VeronSessionInfo, VeronStatus};
use chrono::{DateTime, Local, Utc};

const MODELS_PER_PAGE: usize = 6;
pub const NOTES_PER_PAGE: usize = 5;

/// Main console hub: compact telemetry + clean navigation buttons.
#[allow(clippy::too_many_arguments)]
pub fn render_console(
    lang: BotLang,
    cfg: &BridgeConfig,
    st: &VeronStatus,
    sess: &ChatSession,
    thread_key: &str,
    reminders_count: usize,
    notes_count: usize,
    uptime_secs: u64,
    telemetry: &VpsTelemetry,
    today_tokens: u64,
    daily_limit: u64,
) -> (String, InlineKeyboard) {
    let s = strings(lang);
    let tunnel_dot = if st.online && st.authorized {
        s.status_online
    } else if st.online {
        s.status_auth_required
    } else {
        s.status_offline
    };

    let model = sess
        .model
        .as_deref()
        .or(cfg.agy_model.as_deref())
        .unwrap_or(s.default_label);
    let effort = sess.effort.as_deref().unwrap_or(&cfg.agy_effort);
    let cid: String = sess
        .thread_conversation_id(thread_key)
        .map(|v| v.chars().take(8).collect())
        .unwrap_or_else(|| s.new_label.to_string());
    let budget_tag = if daily_limit > 0 {
        format!(
            "{} / {}",
            format_tokens(today_tokens),
            format_tokens(daily_limit)
        )
    } else {
        format!("{} · ∞", format_tokens(today_tokens))
    };

    let agent_line = match sess.engine {
        ChatEngine::Agy => format!(
            "<code>agent   </code> <code>AGY</code> · <code>{}</code> · <code>{}</code>",
            escape_html(model),
            escape_html(effort),
        ),
        ChatEngine::Groq => format!(
            "<code>agent   </code> <code>GROQ</code> · <code>{}</code>",
            escape_html(&cfg.groq_chat_model),
        ),
    };

    let mut lines = vec![
        hud_header(tr(lang, "console", "консоль")),
        String::new(),
        format!(
            "<code>tunnel  </code> {}  <code>{}:{}</code>  ({})",
            tunnel_dot,
            escape_html(&st.host),
            st.port,
            st.sessions_count
        ),
        format!(
            "<code>vps     </code> <code>{}</code>",
            escape_html(&telemetry.format_compact())
        ),
        agent_line,
        format!(
            "<code>thread  </code> <code>{}</code> · <code>{}</code>",
            escape_html(thread_key),
            escape_html(&cid)
        ),
        format!(
            "<code>tokens  </code> <code>{}</code>",
            escape_html(&budget_tag)
        ),
        format!(
            "<code>queue   </code> <code>{}</code> {} · <code>{}</code> {}",
            reminders_count, s.reminders_word, notes_count, s.notes_word
        ),
        format!(
            "<code>uptime  </code> <code>{}</code> · v{}",
            format_duration_short(uptime_secs),
            env!("CARGO_PKG_VERSION")
        ),
    ];

    if let Some(ref err) = st.error {
        let short_err: String = err.chars().take(120).collect();
        lines.push(String::new());
        lines.push(format!(
            "<i>{}: {}</i>",
            s.note_prefix,
            escape_html(&short_err)
        ));
    }

    let kb = InlineKeyboard::new(vec![
        vec![
            InlineButton::new(s.btn_agent, "nav:agent"),
            InlineButton::new(s.btn_pc, "nav:pc"),
            InlineButton::new(s.btn_notes, "nav:notes"),
        ],
        vec![
            InlineButton::new(s.btn_limits, "nav:limits"),
            InlineButton::new(s.btn_queue, "nav:queue"),
            InlineButton::new(s.btn_sync, "nav:console"),
        ],
    ]);

    (lines.join("\n"), kb)
}

/// Language picker panel (`/lang`).
pub fn render_lang_panel(lang: BotLang) -> (String, InlineKeyboard) {
    let s = strings(lang);
    let text = [
        hud_header(tr(lang, "language", "язык")),
        String::new(),
        format!(
            "<code>active  </code> <code>{}</code> ({})",
            lang.label(),
            lang.native_name()
        ),
        String::new(),
        tr(
            lang,
            "<i>choose interface language for buttons, panels and bot replies</i>",
            "<i>выбери язык интерфейса для кнопок, панелей и ответов бота</i>",
        )
        .to_string(),
    ]
    .join("\n");

    let en_btn = if lang == BotLang::En {
        "▸ English (EN)"
    } else {
        "English (EN)"
    };
    let ru_btn = if lang == BotLang::Ru {
        "▸ Русский (RU)"
    } else {
        "Русский (RU)"
    };

    let kb = InlineKeyboard::new(vec![
        vec![
            InlineButton::new(en_btn, "lang:set:en"),
            InlineButton::new(ru_btn, "lang:set:ru"),
        ],
        vec![InlineButton::new(s.btn_back_console, "nav:console")],
    ]);

    (text, kb)
}

/// Agent configuration panel: effort switcher, model selector, threads, language, session reset.
pub fn render_agent(
    lang: BotLang,
    cfg: &BridgeConfig,
    sess: &ChatSession,
    thread_key: &str,
    timeout_secs: u64,
) -> (String, InlineKeyboard) {
    let s = strings(lang);
    let model = sess
        .model
        .as_deref()
        .or(cfg.agy_model.as_deref())
        .unwrap_or(s.default_label);
    let effort = sess.effort.as_deref().unwrap_or(&cfg.agy_effort);
    let cid: String = sess
        .thread_conversation_id(thread_key)
        .map(|v| v.chars().take(12).collect())
        .unwrap_or_else(|| s.none_label.to_string());

    let groq_ready = !cfg.groq_api_key.trim().is_empty();
    let engine_desc = match sess.engine {
        ChatEngine::Agy => format!(
            "<code>AGY</code> (<code>{}</code>)",
            escape_html(&cfg.agy_mode)
        ),
        ChatEngine::Groq => format!(
            "<code>GROQ</code> (<code>{}</code>)",
            escape_html(&cfg.groq_chat_model)
        ),
    };

    let text = [
        hud_header(tr(lang, "agent", "агент")),
        String::new(),
        format!("<code>engine  </code> {}", engine_desc),
        format!("<code>model   </code> <code>{}</code>", escape_html(model)),
        format!("<code>effort  </code> <code>{}</code>", escape_html(effort)),
        format!(
            "<code>thread  </code> <code>{}</code>",
            escape_html(thread_key)
        ),
        format!("<code>session </code> <code>{}</code>", escape_html(&cid)),
        format!("<code>timeout </code> <code>{}s</code>", timeout_secs),
        format!(
            "<code>lang    </code> <code>{}</code> ({})",
            lang.label(),
            lang.native_name()
        ),
    ]
    .join("\n");

    let eff_btn = |val: &str| {
        let label = if effort.eq_ignore_ascii_case(val) {
            format!("▸ {}", val)
        } else {
            val.to_string()
        };
        InlineButton::new(label, format!("agent:effort:{}", val))
    };

    let agy_label = if sess.engine == ChatEngine::Agy {
        format!("▸ {}", s.agy_btn_label)
    } else {
        s.agy_btn_label.to_string()
    };
    let groq_label = if sess.engine == ChatEngine::Groq {
        format!("▸ {}", s.groq_btn_label)
    } else if groq_ready {
        s.groq_btn_label.to_string()
    } else {
        s.groq_no_key_label.to_string()
    };

    let kb = InlineKeyboard::new(vec![
        vec![
            InlineButton::new(agy_label, "agent:engine:agy"),
            InlineButton::new(groq_label, "agent:engine:groq"),
        ],
        vec![eff_btn("low"), eff_btn("medium"), eff_btn("high")],
        vec![
            InlineButton::new(s.btn_models, "models:page:0"),
            InlineButton::new(s.btn_threads, "nav:threads"),
            InlineButton::new(s.btn_limits, "nav:limits"),
        ],
        vec![
            InlineButton::new(s.btn_new_session, "agent:new"),
            InlineButton::new(format!("🌐 {}", lang.label()), "lang:toggle"),
            InlineButton::new(s.btn_back_console, "nav:console"),
        ],
    ]);

    (text, kb)
}

/// Chat engine switcher panel (`/mode`).
pub fn render_mode_panel(
    lang: BotLang,
    engine: ChatEngine,
    groq_configured: bool,
    groq_model: &str,
    agy_model: &str,
    note: Option<&str>,
) -> (String, InlineKeyboard) {
    let s = strings(lang);
    let groq_status = if groq_configured {
        format!(
            "{} · <code>{}</code>",
            s.mode_groq_ready,
            escape_html(groq_model)
        )
    } else {
        s.mode_groq_missing.to_string()
    };

    let mut lines = vec![
        hud_header(tr(lang, "mode", "режим")),
        String::new(),
        format!("<code>active  </code> <code>{}</code>", engine.label()),
        format!(
            "<code>agy     </code> {} · <code>{}</code>",
            s.mode_agy_desc,
            escape_html(agy_model)
        ),
        format!(
            "<code>groq    </code> {} · {}",
            s.mode_groq_desc, groq_status
        ),
        String::new(),
        s.mode_files_hint.to_string(),
    ];
    if let Some(n) = note {
        lines.push(String::new());
        lines.push(n.to_string());
    }

    let agy_btn = if engine == ChatEngine::Agy {
        format!("▸ {}", s.agy_btn_label)
    } else {
        s.agy_btn_label.to_string()
    };
    let groq_btn = if engine == ChatEngine::Groq {
        format!("▸ {}", s.groq_btn_label)
    } else {
        s.groq_btn_label.to_string()
    };

    let kb = InlineKeyboard::new(vec![
        vec![
            InlineButton::new(agy_btn, "mode:set:agy"),
            InlineButton::new(groq_btn, "mode:set:groq"),
        ],
        vec![
            InlineButton::new(s.btn_agent, "nav:agent"),
            InlineButton::new(s.btn_back_console, "nav:console"),
        ],
    ]);

    (lines.join("\n"), kb)
}

/// Token usage, daily budget & timeout controls panel (`/limits`).
pub fn render_limits(
    lang: BotLang,
    usage: &DailyUsage,
    timeout_secs: u64,
    daily_limit: u64,
) -> (String, InlineKeyboard) {
    let s = strings(lang);
    let limit_str = if daily_limit > 0 {
        let pct = ((usage.total_tokens as f64 / daily_limit as f64) * 100.0).round() as u64;
        format!("{} ({}%)", format_tokens(daily_limit), pct)
    } else {
        s.unlimited_label.to_string()
    };

    let mut lines = vec![
        hud_header(tr(lang, "limits", "лимиты")),
        String::new(),
        format!(
            "<code>date    </code> <code>{}</code>  · <code>{}</code> {}",
            escape_html(&usage.date),
            usage.turns,
            s.turns_word
        ),
        format!(
            "<code>total   </code> <code>{}</code> / <code>{}</code>",
            format_tokens(usage.total_tokens),
            escape_html(&limit_str)
        ),
        format!(
            "<code>split   </code> in <code>{}</code> · out <code>{}</code> · think <code>{}</code> · cache <code>{}</code>",
            format_tokens(usage.input_tokens),
            format_tokens(usage.output_tokens),
            format_tokens(usage.thinking_tokens),
            format_tokens(usage.cache_read_tokens),
        ),
        format!("<code>timeout </code> <code>{}s</code>", timeout_secs),
    ];

    if let Some(ref last) = usage.last_turn {
        lines.push(format!(
            "<code>last    </code> <code>{}</code> · <code>{}</code> {} ({}s)",
            escape_html(&last.model),
            format_tokens(last.total_tokens),
            s.tok_word,
            last.duration_secs
        ));
    }

    let top = usage.top_models(5);
    if !top.is_empty() {
        lines.push(String::new());
        lines.push(s.models_today_title.to_string());
        for (model_name, stats) in top {
            lines.push(format!(
                "· <code>{}</code>  <code>{}</code> {} · <code>{}</code> {}",
                escape_html(model_name),
                stats.turns,
                s.turns_word,
                format_tokens(stats.total_tokens),
                s.tok_word,
            ));
        }
    }

    lines.push(String::new());
    lines.push(
        "<code>/limits timeout &lt;s&gt;</code> · <code>/limits budget &lt;500k|2m|off&gt;</code>"
            .to_string(),
    );

    let t_btn = |sec: u64| {
        let label = if timeout_secs == sec {
            format!("▸ {}s", sec)
        } else {
            format!("{}s", sec)
        };
        InlineButton::new(label, format!("limits:timeout:{}", sec))
    };

    let b_btn = |val: u64, title: &str| {
        let label = if daily_limit == val {
            format!("▸ {}", title)
        } else {
            title.to_string()
        };
        InlineButton::new(label, format!("limits:budget:{}", val))
    };

    let kb = InlineKeyboard::new(vec![
        vec![t_btn(60), t_btn(180), t_btn(300), t_btn(600)],
        vec![
            b_btn(0, "∞"),
            b_btn(500_000, "500k"),
            b_btn(2_000_000, "2M"),
            b_btn(5_000_000, "5M"),
        ],
        vec![
            InlineButton::new(s.btn_reset, "limits:reset"),
            InlineButton::new(s.btn_sync, "nav:limits"),
            InlineButton::new(s.btn_back_console, "nav:console"),
        ],
    ]);

    (lines.join("\n"), kb)
}

/// Named dialog threads & Telegram forum topic panel.
pub fn render_threads(
    lang: BotLang,
    active_thread: &str,
    topic_id: Option<i64>,
    threads: &[ThreadSummary],
    awaiting_name: bool,
) -> (String, InlineKeyboard) {
    let s = strings(lang);
    let mut lines = vec![hud_header(tr(lang, "threads", "треды")), String::new()];

    if let Some(tid) = topic_id {
        lines.push(format!(
            "<code>topic   </code> <code>topic:{}</code>  ({})",
            tid, s.isolated_tag
        ));
    }
    lines.push(format!(
        "<code>active  </code> <code>{}</code>",
        escape_html(active_thread)
    ));
    lines.push(String::new());

    for t in threads.iter().take(10) {
        let marker = if topic_id.is_none() && t.active {
            "▸"
        } else {
            "·"
        };
        let cid_tag = match t.conversation_id.as_deref() {
            Some(cid) => {
                let short: String = cid.chars().take(8).collect();
                format!("<code>{}</code>", escape_html(&short))
            }
            None => format!("<i>{}</i>", s.fresh_label),
        };
        lines.push(format!(
            "{} <b>{}</b>  · <code>{}</code> {} · {}",
            marker,
            escape_html(&t.name),
            t.turns,
            s.turns_word,
            cid_tag
        ));
    }

    lines.push(String::new());
    if awaiting_name {
        lines.push(s.threads_awaiting_hint.to_string());
    } else {
        lines.push(s.threads_cmd_hint.to_string());
    }

    let mut rows: Vec<Vec<InlineButton>> = Vec::new();
    let mut pair: Vec<InlineButton> = Vec::new();
    for t in threads.iter().take(10) {
        let label = if topic_id.is_none() && t.active {
            format!("▸ {}", t.name)
        } else {
            t.name.clone()
        };
        pair.push(InlineButton::new(label, format!("thread:set:{}", t.name)));
        if pair.len() == 2 {
            rows.push(std::mem::take(&mut pair));
        }
    }
    if !pair.is_empty() {
        rows.push(pair);
    }

    let create_btn = if awaiting_name {
        InlineButton::new(s.btn_cancel_new_thread, "thread:cancel_new")
    } else {
        InlineButton::new(s.btn_new_thread, "thread:new")
    };
    rows.push(vec![
        create_btn,
        InlineButton::new(s.btn_reset_active, "thread:reset"),
    ]);

    if topic_id.is_none() && active_thread != DEFAULT_THREAD {
        rows.push(vec![InlineButton::new(
            format!("{} {}", s.btn_delete_prefix, active_thread),
            format!("thread:del:{}", active_thread),
        )]);
    }

    rows.push(vec![
        InlineButton::new(s.btn_back_agent, "nav:agent"),
        InlineButton::new(s.btn_back_console, "nav:console"),
    ]);

    (lines.join("\n"), InlineKeyboard::new(rows))
}

/// Paginated model picker nested inside `{ agent }`.
pub fn render_models(
    lang: BotLang,
    models: &[AgyModelInfo],
    current_model: Option<&str>,
    page: usize,
    error: Option<&str>,
) -> (String, InlineKeyboard) {
    let s = strings(lang);
    let cur = current_model.unwrap_or(s.default_label);

    if let Some(err) = error {
        let text = [
            hud_header(tr(lang, "agent // models", "агент // модели")),
            String::new(),
            format!("<code>error   </code> {}", escape_html(err)),
        ]
        .join("\n");
        let kb = InlineKeyboard::new(vec![vec![
            InlineButton::new(s.btn_retry, "models:refresh"),
            InlineButton::new(s.btn_back_agent, "nav:agent"),
        ]]);
        return (text, kb);
    }

    let total_pages = models.len().div_ceil(MODELS_PER_PAGE).max(1);
    let page = page.min(total_pages - 1);
    let start = page * MODELS_PER_PAGE;
    let slice = &models[start..(start + MODELS_PER_PAGE).min(models.len())];

    let text = [
        hud_header(tr(lang, "agent // models", "агент // модели")),
        String::new(),
        format!("<code>active  </code> <code>{}</code>", escape_html(cur)),
        format!(
            "<code>page    </code> <code>{}/{}</code>  ({} {})",
            page + 1,
            total_pages,
            models.len(),
            s.available_word
        ),
    ]
    .join("\n");

    let mut rows: Vec<Vec<InlineButton>> = Vec::new();
    for pair in slice.chunks(2) {
        let row = pair
            .iter()
            .map(|m| {
                let active = current_model == Some(m.id.as_str());
                let short_label: String = m.label.chars().take(24).collect();
                let btn_text = if active {
                    format!("▸ {}", short_label)
                } else {
                    short_label
                };
                InlineButton::new(btn_text, format!("models:set:{}", m.id))
            })
            .collect();
        rows.push(row);
    }

    let mut nav_row = Vec::new();
    if page > 0 {
        nav_row.push(InlineButton::new(
            s.btn_prev,
            format!("models:page:{}", page - 1),
        ));
    }
    if page + 1 < total_pages {
        nav_row.push(InlineButton::new(
            s.btn_next,
            format!("models:page:{}", page + 1),
        ));
    }
    if !nav_row.is_empty() {
        rows.push(nav_row);
    }

    let def_label = if current_model.is_none() {
        format!("▸ {}", s.default_label)
    } else {
        s.default_label.to_string()
    };
    rows.push(vec![
        InlineButton::new(def_label, "models:set:__default__"),
        InlineButton::new(s.btn_sync, "models:refresh"),
    ]);
    rows.push(vec![InlineButton::new(s.btn_back_agent, "nav:agent")]);

    (text, InlineKeyboard::new(rows))
}

/// Veron PC dashboard panel: tunnel state, active terminal sessions, screenshot & clipboard actions.
pub fn render_pc(
    lang: BotLang,
    st: &VeronStatus,
    sessions: Option<&[VeronSessionInfo]>,
    extra_note: Option<&str>,
) -> (String, InlineKeyboard) {
    let s = strings(lang);
    let state_str = if st.online && st.authorized {
        s.status_online
    } else if st.online {
        s.status_unauthorized
    } else {
        s.status_offline
    };

    let shells_line = match sessions {
        Some(list) => {
            let alive = list.iter().filter(|v| v.is_alive).count();
            if alive == list.len() {
                format!("<code>shells  </code> <code>{}</code>", list.len())
            } else {
                format!(
                    "<code>shells  </code> <code>{} {} / {} {}</code>",
                    alive,
                    s.active_total_fmt_active,
                    list.len(),
                    s.active_total_fmt_total
                )
            }
        }
        None => format!("<code>shells  </code> <code>{}</code>", st.sessions_count),
    };

    let mut lines = vec![
        hud_header(tr(lang, "pc", "пк")),
        String::new(),
        format!(
            "<code>status  </code> {}  <code>{}:{}</code>",
            state_str,
            escape_html(&st.host),
            st.port
        ),
        shells_line,
    ];

    if let Some(list) = sessions {
        lines.push(String::new());
        if list.is_empty() {
            lines.push(s.no_active_sessions.to_string());
        } else {
            for (idx, sess) in list.iter().take(8).enumerate() {
                let alive_dot = if sess.is_alive { "●" } else { "○" };
                let ssh_tag = if sess.server_id.is_some() {
                    " [ssh]"
                } else {
                    ""
                };
                let proc_part = if sess.active_process.is_empty() {
                    String::new()
                } else {
                    format!(" · {}", escape_html(&sess.active_process))
                };
                let cwd_part = if sess.cwd.is_empty() {
                    String::new()
                } else {
                    let chars: Vec<char> = sess.cwd.chars().collect();
                    let tail: String = if chars.len() > 38 {
                        let start = chars.len() - 37;
                        format!("…{}", chars[start..].iter().collect::<String>())
                    } else {
                        sess.cwd.clone()
                    };
                    format!("\n  <code>{}</code>", escape_html(&tail))
                };
                lines.push(format!(
                    "<code>{:02}</code> {} <b>{}</b>{}{}{}",
                    idx + 1,
                    alive_dot,
                    escape_html(&sess.title),
                    ssh_tag,
                    proc_part,
                    cwd_part
                ));
            }
            if list.len() > 8 {
                lines.push(format!(
                    "<i>… +{} {}</i>",
                    list.len() - 8,
                    s.more_sessions_word
                ));
            }
        }
    }

    if let Some(note) = extra_note {
        lines.push(String::new());
        lines.push(note.to_string());
    } else if let Some(ref err) = st.error {
        let short_err: String = err.chars().take(120).collect();
        lines.push(String::new());
        lines.push(format!(
            "<i>{}: {}</i>",
            s.note_prefix,
            escape_html(&short_err)
        ));
    }

    let kb = InlineKeyboard::new(vec![
        vec![
            InlineButton::new(s.btn_screen, "pc:screen"),
            InlineButton::new(s.btn_sessions, "pc:sessions"),
            InlineButton::new(s.btn_read_clip, "pc:clip"),
        ],
        vec![
            InlineButton::new(s.btn_set_clip, "pc:clip:set"),
            InlineButton::new(s.btn_sync, "nav:pc"),
            InlineButton::new(s.btn_back_console, "nav:console"),
        ],
    ]);

    (lines.join("\n"), kb)
}

const CLIPBOARD_PREVIEW_CHARS: usize = 2500;

/// Windows PC clipboard panel for `/clip` and PC dashboard clipboard actions.
pub fn render_clipboard(
    lang: BotLang,
    text: Option<&str>,
    status_note: Option<&str>,
    awaiting_write: bool,
) -> (String, InlineKeyboard) {
    let s = strings(lang);
    let mut lines = vec![hud_header(tr(lang, "clip", "буфер")), String::new()];

    if let Some(content) = text {
        let trimmed = content.trim();
        if trimmed.is_empty() {
            lines.push(s.clip_empty.to_string());
        } else {
            let total_chars = content.chars().count();
            if total_chars > CLIPBOARD_PREVIEW_CHARS {
                let snippet: String = content.chars().take(CLIPBOARD_PREVIEW_CHARS).collect();
                lines.push(format!(
                    "<blockquote expandable>{}</blockquote>\n<i>… {} ({} {})</i>",
                    escape_html(&snippet),
                    s.clip_truncated_word,
                    total_chars,
                    s.clip_chars_total_word
                ));
            } else {
                lines.push(format!(
                    "<blockquote expandable>{}</blockquote>",
                    escape_html(content)
                ));
            }
        }
    }

    if let Some(note) = status_note {
        if text.is_some() {
            lines.push(String::new());
        }
        lines.push(note.to_string());
    }

    lines.push(String::new());
    if awaiting_write {
        lines.push(s.clip_awaiting_hint.to_string());
    } else {
        lines.push(s.clip_cmd_hint.to_string());
    }

    let row1 = if awaiting_write {
        vec![
            InlineButton::new(s.btn_read_clip_icon, "clip:read"),
            InlineButton::new(s.btn_cancel, "clip:cancel"),
        ]
    } else {
        vec![
            InlineButton::new(s.btn_read_clip_icon, "clip:read"),
            InlineButton::new(s.btn_set_clip_icon, "clip:set"),
        ]
    };

    let kb = InlineKeyboard::new(vec![
        row1,
        vec![
            InlineButton::new(s.btn_back_pc, "nav:pc"),
            InlineButton::new(s.btn_back_console, "nav:console"),
        ],
    ]);

    (lines.join("\n"), kb)
}

/// Reminders queue panel with quick per-item cancellation.
pub fn render_queue(lang: BotLang, items: &[Reminder]) -> (String, InlineKeyboard) {
    let s = strings(lang);
    let mut lines = vec![hud_header(tr(lang, "queue", "очередь")), String::new()];

    let mut rows: Vec<Vec<InlineButton>> = Vec::new();
    if items.is_empty() {
        lines.push(s.queue_empty.to_string());
        lines.push(String::new());
        lines.push(s.remind_cmd_example.to_string());
    } else {
        let mut del_row: Vec<InlineButton> = Vec::new();
        for (idx, r) in items.iter().take(8).enumerate() {
            let local = r.due_at.with_timezone(&Local);
            lines.push(format!(
                "<code>{:02}</code>  <code>{}</code>  {}",
                idx + 1,
                local.format("%d.%m %H:%M"),
                escape_html(&r.text)
            ));
            if idx < 6 {
                let short_id: String = r.id.chars().take(12).collect();
                del_row.push(InlineButton::new(
                    format!("× {:02}", idx + 1),
                    format!("rem:del:{}", short_id),
                ));
                if del_row.len() == 3 {
                    rows.push(std::mem::take(&mut del_row));
                }
            }
        }
        if !del_row.is_empty() {
            rows.push(del_row);
        }
        lines.push(String::new());
        lines.push(s.remind_cmd_example.to_string());
    }

    rows.push(vec![
        InlineButton::new(s.btn_sync, "nav:queue"),
        InlineButton::new(s.btn_back_console, "nav:console"),
    ]);

    (lines.join("\n"), InlineKeyboard::new(rows))
}

/// Fired reminder notification with inline snooze buttons (`+15m`, `+1h`, `Tomorrow 10:00`) and dismiss.
pub fn render_fired_reminder(lang: BotLang, rem: &Reminder) -> (String, InlineKeyboard) {
    let s = strings(lang);
    let short_id: String = rem.id.chars().take(12).collect();
    let html = format!(
        "{}\n\n{}",
        hud_header(tr(lang, "reminder", "напоминание")),
        escape_html(&rem.text)
    );
    let kb = InlineKeyboard::new(vec![
        vec![
            InlineButton::new(s.btn_snooze_15m, format!("rem:snooze:15m:{}", short_id)),
            InlineButton::new(s.btn_snooze_1h, format!("rem:snooze:1h:{}", short_id)),
            InlineButton::new(s.btn_snooze_tom10, format!("rem:snooze:tom10:{}", short_id)),
        ],
        vec![
            InlineButton::new(s.btn_done, format!("rem:done:{}", short_id)),
            InlineButton::new(s.btn_queue, "nav:queue"),
        ],
    ]);
    (html, kb)
}

/// Updated card after a fired reminder is snoozed.
pub fn render_snoozed_reminder(
    lang: BotLang,
    text: &str,
    due_at: DateTime<Utc>,
    preset_label: &str,
) -> (String, InlineKeyboard) {
    let s = strings(lang);
    let local = due_at.with_timezone(&Local);
    let html = format!(
        "{}\n\n{}\n\n<code>{}</code> <code>{}</code>  → <code>{}</code>",
        hud_header(tr(lang, "reminder // snoozed", "напоминание // отложено")),
        escape_html(text),
        tr(lang, "snoozed ", "отложено"),
        escape_html(preset_label),
        local.format("%d.%m %H:%M")
    );
    let kb = InlineKeyboard::new(vec![vec![InlineButton::new(s.btn_queue, "nav:queue")]]);
    (html, kb)
}

/// Updated card after a fired reminder is marked done.
pub fn render_dismissed_reminder(lang: BotLang, text: &str) -> String {
    format!(
        "{}\n\n<s>{}</s>",
        hud_header(tr(lang, "reminder // done", "напоминание // готово")),
        escape_html(text)
    )
}

/// Paginated notes panel with search filter, quick creation, and per-item deletion.
pub fn render_notes(
    lang: BotLang,
    notes: &[Note],
    page: usize,
    query: Option<&str>,
    awaiting_note: bool,
) -> (String, InlineKeyboard) {
    let s = strings(lang);
    let header = if query.is_some() {
        hud_header(tr(lang, "notes // search", "заметки // поиск"))
    } else {
        hud_header(tr(lang, "notes", "заметки"))
    };

    let total = notes.len();
    let total_pages = total.div_ceil(NOTES_PER_PAGE).max(1);
    let page = page.min(total_pages - 1);
    let start = page * NOTES_PER_PAGE;
    let slice = &notes[start..(start + NOTES_PER_PAGE).min(total)];

    let mut lines = vec![header, String::new()];
    if let Some(q) = query {
        lines.push(format!(
            "<code>filter  </code> <code>{}</code>  · <code>{}</code> {}",
            escape_html(q),
            total,
            s.matches_word
        ));
    } else {
        lines.push(format!(
            "<code>total   </code> <code>{}</code>  · {} <code>{}/{}</code>",
            total,
            s.page_word,
            page + 1,
            total_pages
        ));
    }

    let mut rows: Vec<Vec<InlineButton>> = Vec::new();
    if slice.is_empty() {
        lines.push(String::new());
        if query.is_some() {
            lines.push(s.notes_no_matches.to_string());
        } else {
            lines.push(s.notes_empty.to_string());
        }
    } else {
        lines.push(String::new());
        let mut del_row: Vec<InlineButton> = Vec::new();
        for item in slice {
            let badge = match item.source {
                NoteSource::Voice => "🎙",
                NoteSource::Text => "✎",
            };
            let single_line = item.text.replace('\n', " ");
            let preview = if single_line.chars().count() > 110 {
                let truncated: String = single_line.chars().take(107).collect();
                format!("{}…", truncated)
            } else {
                single_line
            };
            lines.push(format!(
                "<code>#{}</code> {} <code>{} {}</code>  {}",
                item.id,
                badge,
                escape_html(&item.date),
                escape_html(&item.time),
                escape_html(&preview)
            ));
            del_row.push(InlineButton::new(
                format!("× #{}", item.id),
                format!("note:del:{}:{}", item.id, page),
            ));
        }
        if !del_row.is_empty() {
            rows.push(del_row);
        }
    }

    lines.push(String::new());
    if awaiting_note {
        lines.push(s.notes_awaiting_hint.to_string());
    } else {
        lines.push(
            "<code>/note &lt;text&gt;</code> · <code>/notes &lt;query&gt;</code> · <code>/notes del &lt;id&gt;</code>"
                .to_string(),
        );
    }

    if query.is_some() {
        rows.push(vec![InlineButton::new(s.btn_clear_filter, "notes:page:0")]);
    } else {
        let mut nav_row: Vec<InlineButton> = Vec::new();
        if page > 0 {
            nav_row.push(InlineButton::new(
                s.btn_prev,
                format!("notes:page:{}", page - 1),
            ));
        }
        if page + 1 < total_pages {
            nav_row.push(InlineButton::new(
                s.btn_next,
                format!("notes:page:{}", page + 1),
            ));
        }
        if !nav_row.is_empty() {
            rows.push(nav_row);
        }
    }

    let create_btn = if awaiting_note {
        InlineButton::new(s.btn_cancel, "note:cancel_new")
    } else {
        InlineButton::new(s.btn_new_note, "note:new")
    };
    rows.push(vec![
        create_btn,
        InlineButton::new(s.btn_sync, format!("notes:page:{}", page)),
        InlineButton::new(s.btn_back_console, "nav:console"),
    ]);

    (lines.join("\n"), InlineKeyboard::new(rows))
}

/// Confirmation card after saving a text or voice note.
pub fn render_note_saved(lang: BotLang, note: &Note) -> (String, InlineKeyboard) {
    let s = strings(lang);
    let badge = match note.source {
        NoteSource::Voice => s.badge_voice,
        NoteSource::Text => s.badge_text,
    };
    let preview: String = note.text.chars().take(800).collect();
    let text = [
        hud_header(tr(lang, "notes // saved", "заметки // сохранено")),
        String::new(),
        format!(
            "<code>id      </code> <code>#{}</code>  · {}  · <code>{} {}</code>",
            note.id,
            badge,
            escape_html(&note.date),
            escape_html(&note.time)
        ),
        String::new(),
        format!("<blockquote>{}</blockquote>", escape_html(&preview)),
    ]
    .join("\n");

    let kb = InlineKeyboard::new(vec![vec![
        InlineButton::new(s.btn_notes, "notes:page:0"),
        InlineButton::new(s.btn_new_short, "note:new"),
        InlineButton::new(format!("× #{}", note.id), format!("note:del:{}:0", note.id)),
    ]]);

    (text, kb)
}

/// Live execution HUD shown while `agy` is processing a request.
pub fn render_exec_progress(lang: BotLang, progress: &AgyProgress) -> (String, InlineKeyboard) {
    let s = strings(lang);
    let body = match progress {
        AgyProgress::Thinking { elapsed_secs } => {
            format!(
                "▸ <code>{}</code> · <code>{}s</code>",
                s.exec_thinking, elapsed_secs
            )
        }
        AgyProgress::Step { elapsed_secs, step } => {
            format!(
                "▸ <code>{}</code> · <code>{}s</code>",
                escape_html(step),
                elapsed_secs
            )
        }
        AgyProgress::Streaming {
            elapsed_secs,
            preview,
            ..
        } => {
            format!(
                "▸ <code>{}</code> · <code>{}s</code>\n\n<blockquote>{}</blockquote>",
                s.exec_streaming,
                elapsed_secs,
                escape_html(preview)
            )
        }
    };

    let text = format!("{}\n\n{}", hud_header(tr(lang, "exec", "работаю")), body);
    let kb = InlineKeyboard::new(vec![vec![InlineButton::new(s.btn_abort, "exec:abort")]]);
    (text, kb)
}

/// Status HUD shown when a message arrives while another request is running in the same thread.
pub fn render_queued_status(
    lang: BotLang,
    thread_key: &str,
    position: usize,
) -> (String, InlineKeyboard) {
    let s = strings(lang);
    let text = format!(
        "{}\n\n▸ <code>{}</code> · <code>#{}</code>\n<code>thread  </code> <code>{}</code>\n{}",
        hud_header(tr(lang, "queued", "в очереди")),
        s.queued_waiting,
        position,
        escape_html(thread_key),
        s.queued_auto_hint
    );
    let kb = InlineKeyboard::new(vec![vec![InlineButton::new(
        s.btn_abort_active,
        "exec:abort",
    )]]);
    (text, kb)
}

/// Compact command reference in the Veron netrunner style.
pub fn render_help(lang: BotLang, topics_enabled: bool) -> (String, InlineKeyboard) {
    let s = strings(lang);
    let header = hud_header(tr(lang, "help", "справка"));
    let mut lines: Vec<&str> = match lang {
        BotLang::En => vec![
            header.as_str(),
            "",
            "<code>/status</code>   console hub + vps telemetry",
            "<code>/mode</code>     switch engine (AGY / GROQ fast chat)",
            "<code>/lang</code>     switch bot language (EN / RU)",
            "<code>/limits</code>   token usage, daily budget & timeout",
            "<code>/threads</code>  switch or create dialog thread",
            "<code>/new</code>      reset active thread session",
            "<code>/model</code>    show or set model",
            "<code>/effort</code>   low · medium · high",
            "<code>/veron</code>    pc dashboard (tunnel, sessions, clip)",
            "<code>/clip</code>     read or set pc clipboard",
            "<code>/screen</code>   live pc screenshot",
            "<code>/pc</code>       run powershell on pc",
            "<code>/open</code>     open url or app on pc",
            "<code>/note</code>     save a text or voice note",
            "<code>/notes</code>    browse, search, or delete notes",
            "<code>/remind</code>   schedule reminder",
            "<code>/reminders</code> open reminders queue",
            "<code>/cancel</code>   abort running request",
        ],
        BotLang::Ru => vec![
            header.as_str(),
            "",
            "<code>/status</code>   консоль и телеметрия VPS",
            "<code>/mode</code>     переключить движок (AGY / GROQ)",
            "<code>/lang</code>     язык интерфейса бота (RU / EN)",
            "<code>/limits</code>   токены, дневной лимит и таймаут",
            "<code>/threads</code>  переключить или создать тред",
            "<code>/new</code>      сбросить текущую сессию",
            "<code>/model</code>    показать или сменить модель",
            "<code>/effort</code>   low · medium · high",
            "<code>/veron</code>    панель ПК (туннель, сессии, буфер)",
            "<code>/clip</code>     прочитать или записать буфер ПК",
            "<code>/screen</code>   скриншот экрана Windows ПК",
            "<code>/pc</code>       выполнить PowerShell на ПК",
            "<code>/open</code>     открыть URL или программу на ПК",
            "<code>/note</code>     сохранить текстовую/голосовую заметку",
            "<code>/notes</code>    просмотр, поиск и удаление заметок",
            "<code>/remind</code>   поставить напоминание",
            "<code>/reminders</code> очередь напоминаний",
            "<code>/cancel</code>   остановить текущий запрос",
        ],
    };

    if topics_enabled {
        let topic_line = match lang {
            BotLang::En => "<code>/topic</code>    create a private-chat forum topic",
            BotLang::Ru => "<code>/topic</code>    создать топик-ветку в чате",
        };
        lines.insert(7, topic_line);
    }

    let kb = InlineKeyboard::new(vec![vec![
        InlineButton::new(s.btn_console, "nav:console"),
        InlineButton::new(format!("🌐 {}", lang.label()), "lang:toggle"),
    ]]);
    (lines.join("\n"), kb)
}

/// Renders a compact self-contained HTML/CSS status widget for Bot API 10.4 `sendWidget`.
/// Kept well under 4 KB compressed so Telegram renders it cleanly inside a private-chat bubble.
pub fn render_status_widget_html(
    lang: BotLang,
    veron: &VeronStatus,
    tel: &VpsTelemetry,
    uptime_secs: u64,
) -> String {
    let s = strings(lang);
    let pc_dot = if veron.online { "#34d399" } else { "#f87171" };
    let pc_state = if veron.online { "ONLINE" } else { "OFFLINE" };
    let pc_sub = if veron.online {
        format!(
            "{}:{} · {} {}",
            veron.host, veron.port, veron.sessions_count, s.widget_sessions_word
        )
    } else {
        s.widget_tunnel_closed.to_string()
    };
    let (ram_label, ram_pct) = match (tel.mem_used_mb, tel.mem_total_mb) {
        (Some(u), Some(t)) if t > 0 => (
            format!("{} / {} MB", u, t),
            (u.saturating_mul(100) / t).min(100),
        ),
        _ => ("—".to_string(), 0),
    };
    let disk_pct = tel.disk_used_pct.unwrap_or(0).min(100);
    let disk_sub = match (tel.disk_free_gb, tel.disk_total_gb) {
        (Some(f), Some(t)) => format!("{:.1} {} / {:.0} GB", f, s.widget_gb_free, t),
        _ => "—".to_string(),
    };
    let uptime = format_duration_short(uptime_secs);
    let load = tel
        .load_1m
        .map(|v| format!("{:.2}", v))
        .unwrap_or_else(|| "—".into());

    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><style>
body{{margin:0;padding:14px;background:#0b101b;color:#e5edf7;font:13px/1.4 -apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif}}
.hdr{{display:flex;justify-content:space-between;align-items:center;margin-bottom:10px}}
.ttl{{font-weight:700;letter-spacing:.04em;color:#7dd3fc}}
.pill{{display:inline-flex;align-items:center;gap:6px;padding:3px 9px;border-radius:999px;background:#141c2f;font-size:11px;font-weight:600}}
.dot{{width:8px;height:8px;border-radius:50%;background:{pc_dot}}}
.grid{{display:grid;grid-template-columns:1fr 1fr;gap:8px}}
.card{{background:#121a2b;border:1px solid #1e2a44;border-radius:10px;padding:9px 10px}}
.lbl{{font-size:11px;color:#94a3b8;text-transform:uppercase;letter-spacing:.05em}}
.val{{font-size:15px;font-weight:700;margin-top:2px}}
.bar{{height:5px;border-radius:3px;background:#1e293b;margin-top:6px;overflow:hidden}}
.fill{{height:100%;background:linear-gradient(90deg,#38bdf8,#818cf8)}}
.sub{{font-size:11px;color:#94a3b8;margin-top:4px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}}
</style></head><body>
<div class="hdr"><div class="ttl">{{ veron // hud }}</div><div class="pill"><span class="dot"></span>PC {pc_state}</div></div>
<div class="grid">
  <div class="card"><div class="lbl">RAM</div><div class="val">{ram_label}</div><div class="bar"><div class="fill" style="width:{ram_pct}%"></div></div></div>
  <div class="card"><div class="lbl">Disk</div><div class="val">{disk_pct}%</div><div class="bar"><div class="fill" style="width:{disk_pct}%"></div></div><div class="sub">{disk_sub}</div></div>
  <div class="card"><div class="lbl">Load / Uptime</div><div class="val">{load}</div><div class="sub">up {uptime}</div></div>
  <div class="card"><div class="lbl">Veron PC</div><div class="val">{pc_state}</div><div class="sub">{pc_sub}</div></div>
</div>
</body></html>"#,
        pc_dot = pc_dot,
        pc_state = pc_state,
        ram_label = escape_html(&ram_label),
        ram_pct = ram_pct,
        disk_pct = disk_pct,
        disk_sub = escape_html(&disk_sub),
        load = escape_html(&load),
        uptime = escape_html(&uptime),
        pc_sub = escape_html(&pc_sub),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn console_stays_minimal_with_two_rows() {
        let cfg = BridgeConfig::load(Some(std::path::Path::new("/nonexistent/.env")));
        let st = VeronStatus {
            online: true,
            authorized: true,
            host: "127.0.0.1".to_string(),
            port: 4567,
            sessions_count: 2,
            error: None,
        };
        let mut sess = ChatSession {
            model: Some("gemini-3-pro".to_string()),
            effort: Some("high".to_string()),
            ..ChatSession::default()
        };
        sess.threads.insert(
            "main".to_string(),
            crate::state::ThreadState {
                conversation_id: Some("abcdef123456".to_string()),
                turns: 3,
                updated_at: None,
            },
        );
        let tel = VpsTelemetry {
            load_1m: Some(0.12),
            load_5m: Some(0.24),
            mem_used_mb: Some(1024),
            mem_total_mb: Some(4096),
            disk_used_pct: Some(40),
            disk_free_gb: Some(25.0),
            disk_total_gb: Some(40.0),
            host_uptime_secs: Some(7200),
        };
        let (html, kb) = render_console(
            BotLang::En,
            &cfg,
            &st,
            &sess,
            "main",
            1,
            3,
            95,
            &tel,
            12_500,
            2_000_000,
        );
        assert!(html.contains("{ veron // console }"));
        assert!(html.contains("● online"));
        assert!(html.contains("cpu 0.12/0.24"));
        assert!(html.contains("12.5k / 2.00M"));
        assert!(html.contains("3</code> notes"));
        assert!(html.contains("main"));
        assert!(html.contains("abcdef12"));
        assert_eq!(kb.inline_keyboard.len(), 2);
        assert_eq!(kb.inline_keyboard[0].len(), 3);
        assert_eq!(kb.inline_keyboard[1].len(), 3);

        // Russian localization check
        let (ru_html, ru_kb) = render_console(
            BotLang::Ru,
            &cfg,
            &st,
            &sess,
            "main",
            1,
            3,
            95,
            &tel,
            12_500,
            2_000_000,
        );
        assert!(ru_html.contains("{ veron // консоль }"));
        assert!(ru_html.contains("● онлайн"));
        assert_eq!(ru_kb.inline_keyboard[0][0].text, "{ агент }");
        let _ = PathBuf::new();
    }

    #[test]
    fn limits_panel_renders_usage_breakdown_and_controls() {
        let mut usage = DailyUsage::new("2026-12-01".to_string());
        usage.turns = 3;
        usage.input_tokens = 15_000;
        usage.output_tokens = 5_000;
        usage.thinking_tokens = 2_000;
        usage.cache_read_tokens = 8_000;
        usage.total_tokens = 22_000;
        usage.by_model.insert(
            "gemini-3-pro".to_string(),
            crate::usage::ModelUsage {
                turns: 3,
                input_tokens: 15_000,
                output_tokens: 5_000,
                thinking_tokens: 2_000,
                cache_read_tokens: 8_000,
                total_tokens: 22_000,
            },
        );

        let (html, kb) = render_limits(BotLang::En, &usage, 300, 2_000_000);
        assert!(html.contains("{ veron // limits }"));
        assert!(html.contains("2026-12-01"));
        assert!(html.contains("22.0k"));
        assert!(html.contains("2.00M"));
        assert!(html.contains("gemini-3-pro"));
        assert!(html.contains("300s"));

        let cbs: Vec<&str> = kb
            .inline_keyboard
            .iter()
            .flatten()
            .map(|b| b.callback_data.as_str())
            .collect();
        assert!(cbs.contains(&"limits:timeout:300"));
        assert!(cbs.contains(&"limits:budget:2000000"));
        assert!(cbs.contains(&"limits:reset"));
        assert!(cbs.contains(&"nav:limits"));
    }

    #[test]
    fn exec_progress_includes_abort_button() {
        let (html, kb) = render_exec_progress(
            BotLang::En,
            &AgyProgress::Step {
                elapsed_secs: 7,
                step: "tool_call".to_string(),
            },
        );
        assert!(html.contains("{ veron // exec }"));
        assert!(html.contains("tool_call"));
        assert_eq!(kb.inline_keyboard[0][0].callback_data, "exec:abort");
    }

    #[test]
    fn threads_panel_renders_switch_create_reset_and_delete_controls() {
        let threads = vec![
            ThreadSummary {
                name: "main".to_string(),
                conversation_id: Some("111122223333".to_string()),
                turns: 4,
                updated_at: None,
                active: false,
            },
            ThreadSummary {
                name: "dev".to_string(),
                conversation_id: None,
                turns: 0,
                updated_at: None,
                active: true,
            },
        ];

        let (html, kb) = render_threads(BotLang::En, "dev", None, &threads, false);
        assert!(html.contains("{ veron // threads }"));
        assert!(html.contains("dev"));
        assert!(html.contains("11112222"));
        let all_cb: Vec<&str> = kb
            .inline_keyboard
            .iter()
            .flatten()
            .map(|b| b.callback_data.as_str())
            .collect();
        assert!(all_cb.contains(&"thread:set:main"));
        assert!(all_cb.contains(&"thread:set:dev"));
        assert!(all_cb.contains(&"thread:new"));
        assert!(all_cb.contains(&"thread:reset"));
        assert!(all_cb.contains(&"thread:del:dev"));

        // When inside a forum topic, show topic notice and omit named delete button
        let (topic_html, topic_kb) = render_threads(BotLang::En, "main", Some(777), &threads, true);
        assert!(topic_html.contains("topic:777"));
        let topic_cb: Vec<&str> = topic_kb
            .inline_keyboard
            .iter()
            .flatten()
            .map(|b| b.callback_data.as_str())
            .collect();
        assert!(topic_cb.contains(&"thread:cancel_new"));
        assert!(!topic_cb.iter().any(|c| c.starts_with("thread:del:")));
    }

    #[test]
    fn notes_panel_renders_pagination_search_and_delete_buttons() {
        let sample_notes: Vec<Note> = (1..=7)
            .rev()
            .map(|id| Note {
                id,
                date: "2026-12-01".to_string(),
                time: "06:00".to_string(),
                source: if id % 2 == 0 {
                    NoteSource::Voice
                } else {
                    NoteSource::Text
                },
                text: format!("Note item number {}", id),
                created_at: None,
            })
            .collect();

        // Page 0: 5 items + next button
        let (html0, kb0) = render_notes(BotLang::En, &sample_notes, 0, None, false);
        assert!(html0.contains("{ veron // notes }"));
        assert!(html0.contains("1/2"));
        assert!(html0.contains("#7"));
        assert!(html0.contains("🎙"));
        let cb0: Vec<&str> = kb0
            .inline_keyboard
            .iter()
            .flatten()
            .map(|b| b.callback_data.as_str())
            .collect();
        assert!(cb0.contains(&"note:del:7:0"));
        assert!(cb0.contains(&"notes:page:1"));
        assert!(cb0.contains(&"note:new"));

        // Page 1: 2 items + prev button
        let (html1, kb1) = render_notes(BotLang::En, &sample_notes, 1, None, true);
        assert!(html1.contains("2/2"));
        assert!(html1.contains("send text or voice message"));
        let cb1: Vec<&str> = kb1
            .inline_keyboard
            .iter()
            .flatten()
            .map(|b| b.callback_data.as_str())
            .collect();
        assert!(cb1.contains(&"notes:page:0"));
        assert!(cb1.contains(&"note:cancel_new"));

        // Search filter view
        let (search_html, search_kb) =
            render_notes(BotLang::En, &sample_notes[..1], 0, Some("item"), false);
        assert!(search_html.contains("{ veron // notes // search }"));
        assert!(search_html.contains("item"));
        let search_cb: Vec<&str> = search_kb
            .inline_keyboard
            .iter()
            .flatten()
            .map(|b| b.callback_data.as_str())
            .collect();
        assert!(search_cb.contains(&"notes:page:0"));

        // Saved card
        let (saved_html, saved_kb) = render_note_saved(BotLang::En, &sample_notes[0]);
        assert!(saved_html.contains("{ veron // notes // saved }"));
        assert!(saved_html.contains("#7"));
        let saved_cb: Vec<&str> = saved_kb
            .inline_keyboard
            .iter()
            .flatten()
            .map(|b| b.callback_data.as_str())
            .collect();
        assert!(saved_cb.contains(&"notes:page:0"));
        assert!(saved_cb.contains(&"note:del:7:0"));
    }

    #[test]
    fn pc_dashboard_renders_sessions_and_clipboard_buttons() {
        let st = VeronStatus {
            online: true,
            authorized: true,
            host: "127.0.0.1".to_string(),
            port: 4567,
            sessions_count: 9,
            error: None,
        };
        let mut sessions: Vec<VeronSessionInfo> = (1..=9)
            .map(|i| VeronSessionInfo {
                id: format!("s{}", i),
                title: format!("Shell <{}>", i),
                shell: "pwsh.exe".to_string(),
                cwd: "C:\\dev\\workspace\\very-long-nested-directory\\project".to_string(),
                active_process: if i == 1 {
                    "cargo.exe".to_string()
                } else {
                    "pwsh.exe".to_string()
                },
                is_alive: i != 2,
                status: None,
                server_id: if i == 3 {
                    Some("prod-srv".to_string())
                } else {
                    None
                },
            })
            .collect();
        sessions[0].cwd = "C:\\dev\\veron".to_string();

        let (html, kb) = render_pc(BotLang::En, &st, Some(&sessions), None);
        assert!(html.contains("{ veron // pc }"));
        assert!(html.contains("8 active / 9 total"));
        assert!(html.contains("Shell &lt;1&gt;"));
        assert!(html.contains("cargo.exe"));
        assert!(html.contains("[ssh]"));
        assert!(html.contains("○"));
        assert!(html.contains("+1 more sessions"));

        let cbs: Vec<&str> = kb
            .inline_keyboard
            .iter()
            .flatten()
            .map(|b| b.callback_data.as_str())
            .collect();
        assert!(cbs.contains(&"pc:screen"));
        assert!(cbs.contains(&"pc:sessions"));
        assert!(cbs.contains(&"pc:clip"));
        assert!(cbs.contains(&"pc:clip:set"));
        assert!(cbs.contains(&"nav:pc"));
        assert!(cbs.contains(&"nav:console"));
    }

    #[test]
    fn clipboard_panel_renders_content_truncation_and_awaiting_write() {
        let (empty_html, _) = render_clipboard(BotLang::En, Some("   "), None, false);
        assert!(empty_html.contains("{ veron // clip }"));
        assert!(empty_html.contains("clipboard is empty"));

        let (normal_html, normal_kb) = render_clipboard(
            BotLang::En,
            Some("hello <world> & friends"),
            Some("<i>copied to pc clipboard</i>"),
            false,
        );
        assert!(normal_html.contains("hello &lt;world&gt; &amp; friends"));
        assert!(normal_html.contains("copied to pc clipboard"));
        let normal_cbs: Vec<&str> = normal_kb
            .inline_keyboard
            .iter()
            .flatten()
            .map(|b| b.callback_data.as_str())
            .collect();
        assert!(normal_cbs.contains(&"clip:read"));
        assert!(normal_cbs.contains(&"clip:set"));
        assert!(normal_cbs.contains(&"nav:pc"));

        let huge = "a".repeat(3000);
        let (trunc_html, _) = render_clipboard(BotLang::En, Some(&huge), None, false);
        assert!(trunc_html.contains("3000 chars total"));

        let (wait_html, wait_kb) = render_clipboard(BotLang::En, None, None, true);
        assert!(wait_html.contains("send text in your next message"));
        let wait_cbs: Vec<&str> = wait_kb
            .inline_keyboard
            .iter()
            .flatten()
            .map(|b| b.callback_data.as_str())
            .collect();
        assert!(wait_cbs.contains(&"clip:cancel"));
    }

    #[test]
    fn help_includes_veron_clip_and_lang() {
        let (html, _) = render_help(BotLang::En, false);
        assert!(html.contains("/veron"));
        assert!(html.contains("/clip"));
        assert!(html.contains("/mode"));
        assert!(html.contains("/lang"));
        assert!(!html.contains("/topic"));

        let (ru_html, _) = render_help(BotLang::Ru, true);
        assert!(ru_html.contains("{ veron // справка }"));
        assert!(ru_html.contains("/topic"));
    }

    #[test]
    fn lang_panel_renders_both_languages() {
        let (html, kb) = render_lang_panel(BotLang::Ru);
        assert!(html.contains("{ veron // язык }"));
        assert!(html.contains("Русский"));
        let cbs: Vec<&str> = kb
            .inline_keyboard
            .iter()
            .flatten()
            .map(|b| b.callback_data.as_str())
            .collect();
        assert!(cbs.contains(&"lang:set:en"));
        assert!(cbs.contains(&"lang:set:ru"));
    }

    #[test]
    fn fired_reminder_renders_snooze_and_done_buttons() {
        let rem = Reminder {
            id: "abcdef12-3456-7890-abcd-ef1234567890".to_string(),
            chat_id: 42,
            due_at: Utc::now(),
            text: "Check <release> build".to_string(),
            created_at: Utc::now(),
        };
        let (html, kb) = render_fired_reminder(BotLang::En, &rem);
        assert!(html.contains("{ veron // reminder }"));
        assert!(html.contains("Check &lt;release&gt; build"));

        let cbs: Vec<&str> = kb
            .inline_keyboard
            .iter()
            .flatten()
            .map(|b| b.callback_data.as_str())
            .collect();
        assert!(cbs.contains(&"rem:snooze:15m:abcdef12-345"));
        assert!(cbs.contains(&"rem:snooze:1h:abcdef12-345"));
        assert!(cbs.contains(&"rem:snooze:tom10:abcdef12-345"));
        assert!(cbs.contains(&"rem:done:abcdef12-345"));
        assert!(cbs.contains(&"nav:queue"));

        let (snoozed_html, snoozed_kb) =
            render_snoozed_reminder(BotLang::En, &rem.text, Utc::now(), "+15m");
        assert!(snoozed_html.contains("{ veron // reminder // snoozed }"));
        assert!(snoozed_html.contains("+15m"));
        assert_eq!(snoozed_kb.inline_keyboard[0][0].callback_data, "nav:queue");

        let done_html = render_dismissed_reminder(BotLang::En, &rem.text);
        assert!(done_html.contains("{ veron // reminder // done }"));
        assert!(done_html.contains("<s>Check &lt;release&gt; build</s>"));
    }

    #[test]
    fn mode_panel_and_queued_status_render_expected_controls() {
        let (html, kb) = render_mode_panel(
            BotLang::En,
            ChatEngine::Groq,
            true,
            "llama-3.3-70b-versatile",
            "gemini-3-pro",
            Some("<i>engine → GROQ</i>"),
        );
        assert!(html.contains("{ veron // mode }"));
        assert!(html.contains("GROQ"));
        assert!(html.contains("llama-3.3-70b-versatile"));
        assert!(html.contains("engine → GROQ"));
        let cbs: Vec<&str> = kb
            .inline_keyboard
            .iter()
            .flatten()
            .map(|b| b.callback_data.as_str())
            .collect();
        assert!(cbs.contains(&"mode:set:agy"));
        assert!(cbs.contains(&"mode:set:groq"));

        let (q_html, q_kb) = render_queued_status(BotLang::En, "dev", 2);
        assert!(q_html.contains("{ veron // queued }"));
        assert!(q_html.contains("#2"));
        assert!(q_html.contains("dev"));
        assert_eq!(q_kb.inline_keyboard[0][0].callback_data, "exec:abort");
    }
}
