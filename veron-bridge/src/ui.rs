//! Veron netrunner-styled Telegram panels and inline keyboards.
//! Design principles: generous whitespace, curly-brace headers, monospace telemetry,
//! minimal glyphs, compact top-level navigation with secondary actions nested inside.

use crate::agy::{AgyModelInfo, AgyProgress};
use crate::config::BridgeConfig;
use crate::format::{escape_html, format_duration_short, hud_header};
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
    let tunnel_dot = if st.online && st.authorized {
        "● online"
    } else if st.online {
        "◐ auth required"
    } else {
        "○ offline"
    };

    let model = sess
        .model
        .as_deref()
        .or(cfg.agy_model.as_deref())
        .unwrap_or("default");
    let effort = sess.effort.as_deref().unwrap_or(&cfg.agy_effort);
    let cid: String = sess
        .thread_conversation_id(thread_key)
        .map(|s| s.chars().take(8).collect())
        .unwrap_or_else(|| "new".to_string());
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
        hud_header("console"),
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
            "<code>queue   </code> <code>{}</code> reminders · <code>{}</code> notes",
            reminders_count, notes_count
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
        lines.push(format!("<i>note: {}</i>", escape_html(&short_err)));
    }

    let kb = InlineKeyboard::new(vec![
        vec![
            InlineButton::new("{ agent }", "nav:agent"),
            InlineButton::new("{ pc }", "nav:pc"),
            InlineButton::new("{ notes }", "nav:notes"),
        ],
        vec![
            InlineButton::new("{ limits }", "nav:limits"),
            InlineButton::new("{ queue }", "nav:queue"),
            InlineButton::new("↻ sync", "nav:console"),
        ],
    ]);

    (lines.join("\n"), kb)
}

/// Agent configuration panel: effort switcher, model selector, threads, session reset.
pub fn render_agent(
    cfg: &BridgeConfig,
    sess: &ChatSession,
    thread_key: &str,
    timeout_secs: u64,
) -> (String, InlineKeyboard) {
    let model = sess
        .model
        .as_deref()
        .or(cfg.agy_model.as_deref())
        .unwrap_or("default");
    let effort = sess.effort.as_deref().unwrap_or(&cfg.agy_effort);
    let cid: String = sess
        .thread_conversation_id(thread_key)
        .map(|s| s.chars().take(12).collect())
        .unwrap_or_else(|| "none".to_string());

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
        hud_header("agent"),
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
        "▸ AGY (agent)"
    } else {
        "AGY (agent)"
    };
    let groq_label = if sess.engine == ChatEngine::Groq {
        "▸ GROQ (fast)"
    } else if groq_ready {
        "GROQ (fast)"
    } else {
        "GROQ (no key)"
    };

    let kb = InlineKeyboard::new(vec![
        vec![
            InlineButton::new(agy_label, "agent:engine:agy"),
            InlineButton::new(groq_label, "agent:engine:groq"),
        ],
        vec![eff_btn("low"), eff_btn("medium"), eff_btn("high")],
        vec![
            InlineButton::new("{ models }", "models:page:0"),
            InlineButton::new("{ threads }", "nav:threads"),
            InlineButton::new("{ limits }", "nav:limits"),
        ],
        vec![
            InlineButton::new("new session", "agent:new"),
            InlineButton::new("← console", "nav:console"),
        ],
    ]);

    (text, kb)
}

/// Chat engine switcher panel (`/mode`).
pub fn render_mode_panel(
    engine: ChatEngine,
    groq_configured: bool,
    groq_model: &str,
    agy_model: &str,
    note: Option<&str>,
) -> (String, InlineKeyboard) {
    let groq_status = if groq_configured {
        format!("ready · <code>{}</code>", escape_html(groq_model))
    } else {
        "not configured (set <code>GROQ_API_KEY</code>)".to_string()
    };

    let mut lines = vec![
        hud_header("mode"),
        String::new(),
        format!("<code>active  </code> <code>{}</code>", engine.label()),
        format!(
            "<code>agy     </code> full agent · <code>{}</code>",
            escape_html(agy_model)
        ),
        format!("<code>groq    </code> fast chat · {}", groq_status),
        String::new(),
        "<i>files &amp; images automatically route to AGY</i>".to_string(),
    ];
    if let Some(n) = note {
        lines.push(String::new());
        lines.push(n.to_string());
    }

    let agy_btn = if engine == ChatEngine::Agy {
        "▸ AGY (agent)"
    } else {
        "AGY (agent)"
    };
    let groq_btn = if engine == ChatEngine::Groq {
        "▸ GROQ (fast)"
    } else {
        "GROQ (fast)"
    };

    let kb = InlineKeyboard::new(vec![
        vec![
            InlineButton::new(agy_btn, "mode:set:agy"),
            InlineButton::new(groq_btn, "mode:set:groq"),
        ],
        vec![
            InlineButton::new("{ agent }", "nav:agent"),
            InlineButton::new("← console", "nav:console"),
        ],
    ]);

    (lines.join("\n"), kb)
}

/// Token usage, daily budget & timeout controls panel (`/limits`).
pub fn render_limits(
    usage: &DailyUsage,
    timeout_secs: u64,
    daily_limit: u64,
) -> (String, InlineKeyboard) {
    let limit_str = if daily_limit > 0 {
        let pct = ((usage.total_tokens as f64 / daily_limit as f64) * 100.0).round() as u64;
        format!("{} ({}%)", format_tokens(daily_limit), pct)
    } else {
        "unlimited".to_string()
    };

    let mut lines = vec![
        hud_header("limits"),
        String::new(),
        format!(
            "<code>date    </code> <code>{}</code>  · <code>{}</code> turns",
            escape_html(&usage.date),
            usage.turns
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
            "<code>last    </code> <code>{}</code> · <code>{}</code> tok ({}s)",
            escape_html(&last.model),
            format_tokens(last.total_tokens),
            last.duration_secs
        ));
    }

    let top = usage.top_models(5);
    if !top.is_empty() {
        lines.push(String::new());
        lines.push("<b>models today</b>".to_string());
        for (model_name, stats) in top {
            lines.push(format!(
                "· <code>{}</code>  <code>{}</code> turns · <code>{}</code> tok",
                escape_html(model_name),
                stats.turns,
                format_tokens(stats.total_tokens),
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
            InlineButton::new("× reset", "limits:reset"),
            InlineButton::new("↻ sync", "nav:limits"),
            InlineButton::new("← console", "nav:console"),
        ],
    ]);

    (lines.join("\n"), kb)
}

/// Named dialog threads & Telegram forum topic panel.
pub fn render_threads(
    active_thread: &str,
    topic_id: Option<i64>,
    threads: &[ThreadSummary],
    awaiting_name: bool,
) -> (String, InlineKeyboard) {
    let mut lines = vec![hud_header("threads"), String::new()];

    if let Some(tid) = topic_id {
        lines.push(format!(
            "<code>topic   </code> <code>topic:{}</code>  (isolated)",
            tid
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
            None => "<i>fresh</i>".to_string(),
        };
        lines.push(format!(
            "{} <b>{}</b>  · <code>{}</code> turns · {}",
            marker,
            escape_html(&t.name),
            t.turns,
            cid_tag
        ));
    }

    lines.push(String::new());
    if awaiting_name {
        lines.push(
            "<i>send a new thread name in your next message (e.g. dev, work)</i>".to_string(),
        );
    } else {
        lines.push(
            "<code>/threads &lt;name&gt;</code> switch/create · <code>/threads del &lt;name&gt;</code>"
                .to_string(),
        );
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
        InlineButton::new("× cancel new", "thread:cancel_new")
    } else {
        InlineButton::new("+ new thread", "thread:new")
    };
    rows.push(vec![
        create_btn,
        InlineButton::new("reset active", "thread:reset"),
    ]);

    if topic_id.is_none() && active_thread != DEFAULT_THREAD {
        rows.push(vec![InlineButton::new(
            format!("× delete {}", active_thread),
            format!("thread:del:{}", active_thread),
        )]);
    }

    rows.push(vec![
        InlineButton::new("← agent", "nav:agent"),
        InlineButton::new("← console", "nav:console"),
    ]);

    (lines.join("\n"), InlineKeyboard::new(rows))
}

/// Paginated model picker nested inside `{ agent }`.
pub fn render_models(
    models: &[AgyModelInfo],
    current_model: Option<&str>,
    page: usize,
    error: Option<&str>,
) -> (String, InlineKeyboard) {
    let cur = current_model.unwrap_or("default");

    if let Some(err) = error {
        let text = [
            hud_header("agent // models"),
            String::new(),
            format!("<code>error   </code> {}", escape_html(err)),
        ]
        .join("\n");
        let kb = InlineKeyboard::new(vec![vec![
            InlineButton::new("↻ retry", "models:refresh"),
            InlineButton::new("← agent", "nav:agent"),
        ]]);
        return (text, kb);
    }

    let total_pages = models.len().div_ceil(MODELS_PER_PAGE).max(1);
    let page = page.min(total_pages - 1);
    let start = page * MODELS_PER_PAGE;
    let slice = &models[start..(start + MODELS_PER_PAGE).min(models.len())];

    let text = [
        hud_header("agent // models"),
        String::new(),
        format!("<code>active  </code> <code>{}</code>", escape_html(cur)),
        format!(
            "<code>page    </code> <code>{}/{}</code>  ({} available)",
            page + 1,
            total_pages,
            models.len()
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
            "‹ prev",
            format!("models:page:{}", page - 1),
        ));
    }
    if page + 1 < total_pages {
        nav_row.push(InlineButton::new(
            "next ›",
            format!("models:page:{}", page + 1),
        ));
    }
    if !nav_row.is_empty() {
        rows.push(nav_row);
    }

    let def_label = if current_model.is_none() {
        "▸ default"
    } else {
        "default"
    };
    rows.push(vec![
        InlineButton::new(def_label, "models:set:__default__"),
        InlineButton::new("↻ sync", "models:refresh"),
    ]);
    rows.push(vec![InlineButton::new("← agent", "nav:agent")]);

    (text, InlineKeyboard::new(rows))
}

/// Veron PC dashboard panel: tunnel state, active terminal sessions, screenshot & clipboard actions.
pub fn render_pc(
    st: &VeronStatus,
    sessions: Option<&[VeronSessionInfo]>,
    extra_note: Option<&str>,
) -> (String, InlineKeyboard) {
    let state_str = if st.online && st.authorized {
        "● online"
    } else if st.online {
        "◐ unauthorized"
    } else {
        "○ offline"
    };

    let shells_line = match sessions {
        Some(list) => {
            let alive = list.iter().filter(|s| s.is_alive).count();
            if alive == list.len() {
                format!("<code>shells  </code> <code>{}</code>", list.len())
            } else {
                format!(
                    "<code>shells  </code> <code>{} active / {} total</code>",
                    alive,
                    list.len()
                )
            }
        }
        None => format!("<code>shells  </code> <code>{}</code>", st.sessions_count),
    };

    let mut lines = vec![
        hud_header("pc"),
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
            lines.push("<i>no active terminal sessions</i>".to_string());
        } else {
            for (idx, s) in list.iter().take(8).enumerate() {
                let alive_dot = if s.is_alive { "●" } else { "○" };
                let ssh_tag = if s.server_id.is_some() { " [ssh]" } else { "" };
                let proc_part = if s.active_process.is_empty() {
                    String::new()
                } else {
                    format!(" · {}", escape_html(&s.active_process))
                };
                let cwd_part = if s.cwd.is_empty() {
                    String::new()
                } else {
                    let chars: Vec<char> = s.cwd.chars().collect();
                    let tail: String = if chars.len() > 38 {
                        let start = chars.len() - 37;
                        format!("…{}", chars[start..].iter().collect::<String>())
                    } else {
                        s.cwd.clone()
                    };
                    format!("\n  <code>{}</code>", escape_html(&tail))
                };
                lines.push(format!(
                    "<code>{:02}</code> {} <b>{}</b>{}{}{}",
                    idx + 1,
                    alive_dot,
                    escape_html(&s.title),
                    ssh_tag,
                    proc_part,
                    cwd_part
                ));
            }
            if list.len() > 8 {
                lines.push(format!("<i>… +{} more sessions</i>", list.len() - 8));
            }
        }
    }

    if let Some(note) = extra_note {
        lines.push(String::new());
        lines.push(note.to_string());
    } else if let Some(ref err) = st.error {
        let short_err: String = err.chars().take(120).collect();
        lines.push(String::new());
        lines.push(format!("<i>note: {}</i>", escape_html(&short_err)));
    }

    let kb = InlineKeyboard::new(vec![
        vec![
            InlineButton::new("screen", "pc:screen"),
            InlineButton::new("sessions", "pc:sessions"),
            InlineButton::new("read clip", "pc:clip"),
        ],
        vec![
            InlineButton::new("set clip", "pc:clip:set"),
            InlineButton::new("↻ sync", "nav:pc"),
            InlineButton::new("← console", "nav:console"),
        ],
    ]);

    (lines.join("\n"), kb)
}

const CLIPBOARD_PREVIEW_CHARS: usize = 2500;

/// Windows PC clipboard panel for `/clip` and PC dashboard clipboard actions.
pub fn render_clipboard(
    text: Option<&str>,
    status_note: Option<&str>,
    awaiting_write: bool,
) -> (String, InlineKeyboard) {
    let mut lines = vec![hud_header("clip"), String::new()];

    if let Some(content) = text {
        let trimmed = content.trim();
        if trimmed.is_empty() {
            lines.push("<i>clipboard is empty</i>".to_string());
        } else {
            let total_chars = content.chars().count();
            if total_chars > CLIPBOARD_PREVIEW_CHARS {
                let snippet: String = content.chars().take(CLIPBOARD_PREVIEW_CHARS).collect();
                lines.push(format!(
                    "<blockquote expandable>{}</blockquote>\n<i>… truncated ({} chars total)</i>",
                    escape_html(&snippet),
                    total_chars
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
        lines.push("<i>send text in your next message to copy to pc clipboard…</i>".to_string());
    } else {
        lines.push("<code>/clip text to copy</code>".to_string());
    }

    let row1 = if awaiting_write {
        vec![
            InlineButton::new("↻ read", "clip:read"),
            InlineButton::new("× cancel", "clip:cancel"),
        ]
    } else {
        vec![
            InlineButton::new("↻ read", "clip:read"),
            InlineButton::new("✎ set clip", "clip:set"),
        ]
    };

    let kb = InlineKeyboard::new(vec![
        row1,
        vec![
            InlineButton::new("← pc", "nav:pc"),
            InlineButton::new("← console", "nav:console"),
        ],
    ]);

    (lines.join("\n"), kb)
}

/// Reminders queue panel with quick per-item cancellation.
pub fn render_queue(items: &[Reminder]) -> (String, InlineKeyboard) {
    let mut lines = vec![hud_header("queue"), String::new()];

    let mut rows: Vec<Vec<InlineButton>> = Vec::new();
    if items.is_empty() {
        lines.push("<i>queue is empty</i>".to_string());
        lines.push(String::new());
        lines.push("<code>/remind 30m check build</code>".to_string());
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
        lines.push("<code>/remind 30m check build</code>".to_string());
    }

    rows.push(vec![
        InlineButton::new("↻ sync", "nav:queue"),
        InlineButton::new("← console", "nav:console"),
    ]);

    (lines.join("\n"), InlineKeyboard::new(rows))
}

/// Fired reminder notification with inline snooze buttons (`+15m`, `+1h`, `Завтра 10:00`) and dismiss.
pub fn render_fired_reminder(rem: &Reminder) -> (String, InlineKeyboard) {
    let short_id: String = rem.id.chars().take(12).collect();
    let html = format!("{}\n\n{}", hud_header("reminder"), escape_html(&rem.text));
    let kb = InlineKeyboard::new(vec![
        vec![
            InlineButton::new("⏰ +15m", format!("rem:snooze:15m:{}", short_id)),
            InlineButton::new("⏰ +1h", format!("rem:snooze:1h:{}", short_id)),
            InlineButton::new("🌅 Завтра 10:00", format!("rem:snooze:tom10:{}", short_id)),
        ],
        vec![
            InlineButton::new("✓ done", format!("rem:done:{}", short_id)),
            InlineButton::new("{ queue }", "nav:queue"),
        ],
    ]);
    (html, kb)
}

/// Updated card after a fired reminder is snoozed.
pub fn render_snoozed_reminder(
    text: &str,
    due_at: DateTime<Utc>,
    preset_label: &str,
) -> (String, InlineKeyboard) {
    let local = due_at.with_timezone(&Local);
    let html = format!(
        "{}\n\n{}\n\n<code>snoozed </code> <code>{}</code>  → <code>{}</code>",
        hud_header("reminder // snoozed"),
        escape_html(text),
        escape_html(preset_label),
        local.format("%d.%m %H:%M")
    );
    let kb = InlineKeyboard::new(vec![vec![InlineButton::new("{ queue }", "nav:queue")]]);
    (html, kb)
}

/// Updated card after a fired reminder is marked done.
pub fn render_dismissed_reminder(text: &str) -> String {
    format!(
        "{}\n\n<s>{}</s>",
        hud_header("reminder // done"),
        escape_html(text)
    )
}

/// Paginated notes panel with search filter, quick creation, and per-item deletion.
pub fn render_notes(
    notes: &[Note],
    page: usize,
    query: Option<&str>,
    awaiting_note: bool,
) -> (String, InlineKeyboard) {
    let header = if query.is_some() {
        hud_header("notes // search")
    } else {
        hud_header("notes")
    };

    let total = notes.len();
    let total_pages = total.div_ceil(NOTES_PER_PAGE).max(1);
    let page = page.min(total_pages - 1);
    let start = page * NOTES_PER_PAGE;
    let slice = &notes[start..(start + NOTES_PER_PAGE).min(total)];

    let mut lines = vec![header, String::new()];
    if let Some(q) = query {
        lines.push(format!(
            "<code>filter  </code> <code>{}</code>  · <code>{}</code> matches",
            escape_html(q),
            total
        ));
    } else {
        lines.push(format!(
            "<code>total   </code> <code>{}</code>  · page <code>{}/{}</code>",
            total,
            page + 1,
            total_pages
        ));
    }

    let mut rows: Vec<Vec<InlineButton>> = Vec::new();
    if slice.is_empty() {
        lines.push(String::new());
        if query.is_some() {
            lines.push("<i>no notes match your search</i>".to_string());
        } else {
            lines.push("<i>no notes yet</i>".to_string());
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
        lines.push("<i>send text or voice message to save as a note</i>".to_string());
    } else {
        lines.push(
            "<code>/note &lt;text&gt;</code> · <code>/notes &lt;query&gt;</code> · <code>/notes del &lt;id&gt;</code>"
                .to_string(),
        );
    }

    if query.is_some() {
        rows.push(vec![InlineButton::new("× clear filter", "notes:page:0")]);
    } else {
        let mut nav_row: Vec<InlineButton> = Vec::new();
        if page > 0 {
            nav_row.push(InlineButton::new(
                "‹ prev",
                format!("notes:page:{}", page - 1),
            ));
        }
        if page + 1 < total_pages {
            nav_row.push(InlineButton::new(
                "next ›",
                format!("notes:page:{}", page + 1),
            ));
        }
        if !nav_row.is_empty() {
            rows.push(nav_row);
        }
    }

    let create_btn = if awaiting_note {
        InlineButton::new("× cancel", "note:cancel_new")
    } else {
        InlineButton::new("+ new note", "note:new")
    };
    rows.push(vec![
        create_btn,
        InlineButton::new("↻ sync", format!("notes:page:{}", page)),
        InlineButton::new("← console", "nav:console"),
    ]);

    (lines.join("\n"), InlineKeyboard::new(rows))
}

/// Confirmation card after saving a text or voice note.
pub fn render_note_saved(note: &Note) -> (String, InlineKeyboard) {
    let badge = match note.source {
        NoteSource::Voice => "🎙 voice",
        NoteSource::Text => "✎ text",
    };
    let preview: String = note.text.chars().take(800).collect();
    let text = [
        hud_header("notes // saved"),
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
        InlineButton::new("{ notes }", "notes:page:0"),
        InlineButton::new("+ new", "note:new"),
        InlineButton::new(format!("× #{}", note.id), format!("note:del:{}:0", note.id)),
    ]]);

    (text, kb)
}

/// Live execution HUD shown while `agy` is processing a request.
pub fn render_exec_progress(progress: &AgyProgress) -> (String, InlineKeyboard) {
    let body = match progress {
        AgyProgress::Thinking { elapsed_secs } => {
            format!("▸ <code>thinking</code> · <code>{}s</code>", elapsed_secs)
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
                "▸ <code>streaming</code> · <code>{}s</code>\n\n<blockquote>{}</blockquote>",
                elapsed_secs,
                escape_html(preview)
            )
        }
    };

    let text = format!("{}\n\n{}", hud_header("exec"), body);
    let kb = InlineKeyboard::new(vec![vec![InlineButton::new("× abort", "exec:abort")]]);
    (text, kb)
}

/// Status HUD shown when a message arrives while another request is running in the same thread.
pub fn render_queued_status(thread_key: &str, position: usize) -> (String, InlineKeyboard) {
    let text = format!(
        "{}\n\n▸ <code>waiting in queue</code> · <code>#{}</code>\n<code>thread  </code> <code>{}</code>\n<i>will start automatically once the active request finishes</i>",
        hud_header("queued"),
        position,
        escape_html(thread_key)
    );
    let kb = InlineKeyboard::new(vec![vec![InlineButton::new(
        "× abort active",
        "exec:abort",
    )]]);
    (text, kb)
}

/// Compact command reference in the Veron netrunner style.
pub fn render_help() -> (String, InlineKeyboard) {
    let header = hud_header("help");
    let text = [
        header.as_str(),
        "",
        "<code>/status</code>   console hub + vps telemetry",
        "<code>/mode</code>     switch engine (AGY / GROQ fast chat)",
        "<code>/limits</code>   token usage, daily budget & timeout",
        "<code>/threads</code>  switch or create dialog thread",
        "<code>/topic</code>    create a private-chat forum topic",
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
    ]
    .join("\n");

    let kb = InlineKeyboard::new(vec![vec![InlineButton::new("{ console }", "nav:console")]]);
    (text, kb)
}

/// Renders a compact self-contained HTML/CSS status widget for Bot API 10.4 `sendWidget`.
/// Kept well under 4 KB compressed so Telegram renders it cleanly inside a private-chat bubble.
pub fn render_status_widget_html(
    veron: &VeronStatus,
    tel: &VpsTelemetry,
    uptime_secs: u64,
) -> String {
    let pc_dot = if veron.online { "#34d399" } else { "#f87171" };
    let pc_state = if veron.online { "ONLINE" } else { "OFFLINE" };
    let pc_sub = if veron.online {
        format!(
            "{}:{} · {} session(s)",
            veron.host, veron.port, veron.sessions_count
        )
    } else {
        "reverse tunnel closed".to_string()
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
        (Some(f), Some(t)) => format!("{:.1} GB free / {:.0} GB", f, t),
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
        let (html, kb) =
            render_console(&cfg, &st, &sess, "main", 1, 3, 95, &tel, 12_500, 2_000_000);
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

        let (html, kb) = render_limits(&usage, 300, 2_000_000);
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
        let (html, kb) = render_exec_progress(&AgyProgress::Step {
            elapsed_secs: 7,
            step: "tool_call".to_string(),
        });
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

        let (html, kb) = render_threads("dev", None, &threads, false);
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
        let (topic_html, topic_kb) = render_threads("main", Some(777), &threads, true);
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
        let (html0, kb0) = render_notes(&sample_notes, 0, None, false);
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
        let (html1, kb1) = render_notes(&sample_notes, 1, None, true);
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
        let (search_html, search_kb) = render_notes(&sample_notes[..1], 0, Some("item"), false);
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
        let (saved_html, saved_kb) = render_note_saved(&sample_notes[0]);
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

        let (html, kb) = render_pc(&st, Some(&sessions), None);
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
        let (empty_html, _) = render_clipboard(Some("   "), None, false);
        assert!(empty_html.contains("{ veron // clip }"));
        assert!(empty_html.contains("clipboard is empty"));

        let (normal_html, normal_kb) = render_clipboard(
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
        let (trunc_html, _) = render_clipboard(Some(&huge), None, false);
        assert!(trunc_html.contains("3000 chars total"));

        let (wait_html, wait_kb) = render_clipboard(None, None, true);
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
    fn help_includes_veron_and_clip() {
        let (html, _) = render_help();
        assert!(html.contains("/veron"));
        assert!(html.contains("/clip"));
        assert!(html.contains("/mode"));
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
        let (html, kb) = render_fired_reminder(&rem);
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

        let (snoozed_html, snoozed_kb) = render_snoozed_reminder(&rem.text, Utc::now(), "+15m");
        assert!(snoozed_html.contains("{ veron // reminder // snoozed }"));
        assert!(snoozed_html.contains("+15m"));
        assert_eq!(snoozed_kb.inline_keyboard[0][0].callback_data, "nav:queue");

        let done_html = render_dismissed_reminder(&rem.text);
        assert!(done_html.contains("{ veron // reminder // done }"));
        assert!(done_html.contains("<s>Check &lt;release&gt; build</s>"));
    }

    #[test]
    fn mode_panel_and_queued_status_render_expected_controls() {
        let (html, kb) = render_mode_panel(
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

        let (q_html, q_kb) = render_queued_status("dev", 2);
        assert!(q_html.contains("{ veron // queued }"));
        assert!(q_html.contains("#2"));
        assert!(q_html.contains("dev"));
        assert_eq!(q_kb.inline_keyboard[0][0].callback_data, "exec:abort");
    }
}
