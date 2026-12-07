use clap::{Parser, Subcommand};
use std::path::PathBuf;
use veron_bridge::config::BridgeConfig;
use veron_bridge::daemon;
use veron_bridge::mind::{run_mind_command, MindCommand};
use veron_bridge::notes::{NoteSource, NotesStore};
use veron_bridge::reminders::{parse_reminder_spec, RemindersStore};
use veron_bridge::telegram::TelegramClient;
use veron_bridge::veron_client::VeronClient;

#[derive(Parser)]
#[command(
    name = "veron-bridge",
    version,
    about = "Lightweight Rust Telegram + Veron reverse-tunnel bridge daemon and CLI"
)]
struct Cli {
    /// Optional path to .env file
    #[arg(long, global = true)]
    env: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Run the Telegram bridge daemon (long-polling + reminders)
    #[command(alias = "bot")]
    Daemon,

    /// Check Veron reverse-tunnel connectivity
    VeronStatus,

    /// Execute a PowerShell command on the Windows PC via Veron
    PcExec {
        ps_command: String,
        #[arg(long, default_value_t = 25)]
        timeout: u64,
        #[arg(long)]
        cwd: Option<String>,
    },

    /// Open a URL or app on the Windows PC via Veron
    PcOpen { target: String },

    /// Capture a live full-desktop JPEG screenshot of the Windows PC via Veron
    PcScreen {
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long, default_value_t = 80)]
        quality: u8,
        #[arg(long)]
        tg: bool,
    },

    /// Read or write the Windows PC clipboard via Veron
    PcClip {
        /// Text to copy to the PC clipboard (omit to read current clipboard)
        text: Vec<String>,
    },

    /// Send a text message (Rich Message / Markdown by default), photo, or file to the owner's Telegram chat
    TgSend {
        #[arg(long, default_value = "")]
        text: String,
        #[arg(long = "file")]
        file_path: Option<PathBuf>,
        #[arg(long = "photo")]
        photo_path: Option<PathBuf>,
        #[arg(long)]
        chat_id: Option<i64>,
        #[arg(long)]
        thread_id: Option<i64>,
        /// Send raw plain text via sendMessage instead of Bot API 10.5 Rich Message
        #[arg(long)]
        plain: bool,
    },

    /// Send a self-contained HTML widget via Bot API 10.4 sendWidget (private chats)
    TgWidget {
        #[arg(long)]
        html: String,
        #[arg(long)]
        width: Option<u32>,
        #[arg(long)]
        height: Option<u32>,
        #[arg(long)]
        caption: Option<String>,
        #[arg(long)]
        chat_id: Option<i64>,
        #[arg(long)]
        thread_id: Option<i64>,
    },

    /// Schedule or list zero-token Telegram reminders
    Remind {
        #[arg(long)]
        list: bool,
        #[arg(long)]
        chat_id: Option<i64>,
        spec: Vec<String>,
    },

    /// Save, list, search, or delete structured notes
    #[command(alias = "notes")]
    Note {
        /// List all notes (JSON)
        #[arg(long)]
        list: bool,
        /// Search notes by query (case-insensitive)
        #[arg(long)]
        search: Option<String>,
        /// Delete a note by numeric ID
        #[arg(long)]
        delete: Option<u64>,
        /// Mark note source as voice instead of text
        #[arg(long)]
        voice: bool,
        /// Note text to save
        text: Vec<String>,
    },

    /// Inspect or append to cross-session markdown memory (veron-mind)
    Mind {
        #[command(subcommand)]
        action: MindCommand,
    },

    /// Print version string
    Version,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    let cfg = BridgeConfig::load(cli.env.as_deref());

    let exit_code = match run(cli.command, cfg).await {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {}", err);
            1
        }
    };
    std::process::exit(exit_code);
}

async fn run(command: Commands, cfg: BridgeConfig) -> Result<i32, String> {
    match command {
        Commands::Version => {
            println!("veron-bridge {}", env!("CARGO_PKG_VERSION"));
            Ok(0)
        }
        Commands::Daemon => {
            daemon::run_daemon(cfg).await?;
            Ok(0)
        }
        Commands::VeronStatus => {
            let client = VeronClient::new(
                &cfg.veron_host,
                cfg.veron_port,
                &cfg.veron_token,
                cfg.veron_token_file,
            )?;
            let status = client.get_status().await;
            println!(
                "{}",
                serde_json::to_string_pretty(&status).unwrap_or_default()
            );
            Ok(if status.online { 0 } else { 1 })
        }
        Commands::PcExec {
            ps_command,
            timeout,
            cwd,
        } => {
            let client = VeronClient::new(
                &cfg.veron_host,
                cfg.veron_port,
                &cfg.veron_token,
                cfg.veron_token_file,
            )?;
            let out = client
                .exec_powershell(&ps_command, timeout, cwd.as_deref())
                .await?;
            print!("{}", out);
            Ok(0)
        }
        Commands::PcOpen { target } => {
            let client = VeronClient::new(
                &cfg.veron_host,
                cfg.veron_port,
                &cfg.veron_token,
                cfg.veron_token_file,
            )?;
            let trimmed = target.trim();
            if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                let res = client.open_url(trimmed).await?;
                println!("{}", serde_json::to_string(&res).unwrap_or_default());
            } else {
                let escaped = trimmed.replace('\'', "''");
                let out = client
                    .exec_powershell(
                        &format!(
                            "Start-Process -FilePath '{}'; Write-Output 'LAUNCHED'",
                            escaped
                        ),
                        15,
                        None,
                    )
                    .await?;
                print!("{}", out);
            }
            Ok(0)
        }
        Commands::PcScreen { out, quality, tg } => {
            let client = VeronClient::new(
                &cfg.veron_host,
                cfg.veron_port,
                &cfg.veron_token,
                cfg.veron_token_file.clone(),
            )?;
            let bytes = client.capture_screen(quality).await?;
            let out_path = match out {
                Some(p) => {
                    if let Some(parent) = p.parent() {
                        if !parent.as_os_str().is_empty() {
                            std::fs::create_dir_all(parent)
                                .map_err(|e| format!("Failed to create output dir: {}", e))?;
                        }
                    }
                    p
                }
                None => {
                    let media = cfg.media_dir();
                    std::fs::create_dir_all(&media)
                        .map_err(|e| format!("Failed to create media dir: {}", e))?;
                    media.join(format!("pc_screen_{}.jpg", chrono::Utc::now().timestamp()))
                }
            };
            std::fs::write(&out_path, &bytes)
                .map_err(|e| format!("Failed to save screenshot: {}", e))?;

            if tg && !cfg.telegram_bot_token.is_empty() {
                if let Some(chat_id) = cfg.owner_chat_id {
                    let tg_client = TelegramClient::new(&cfg.telegram_bot_token)?;
                    let filename = out_path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("pc_screen.jpg");
                    tg_client
                        .send_photo(chat_id, bytes.clone(), filename, "Windows PC screen")
                        .await?;
                }
            }

            println!(
                "{}",
                serde_json::json!({
                    "path": out_path.to_string_lossy(),
                    "bytes": bytes.len(),
                })
            );
            Ok(0)
        }
        Commands::PcClip { text } => {
            let client = VeronClient::new(
                &cfg.veron_host,
                cfg.veron_port,
                &cfg.veron_token,
                cfg.veron_token_file,
            )?;
            if text.is_empty() {
                let clip = client.get_clipboard().await?;
                print!("{}", clip);
            } else {
                let joined = text.join(" ");
                client.set_clipboard(&joined).await?;
                println!(
                    "{}",
                    serde_json::json!({ "ok": true, "chars": joined.chars().count() })
                );
            }
            Ok(0)
        }
        Commands::TgSend {
            text,
            file_path,
            photo_path,
            chat_id,
            thread_id,
            plain,
        } => {
            let tg = TelegramClient::new(&cfg.telegram_bot_token)?;
            let target_chat = chat_id
                .or(cfg.owner_chat_id)
                .ok_or_else(|| "OWNER_CHAT_ID is not configured (or pass --chat-id)".to_string())?;

            let msg_id = if let Some(photo) = photo_path {
                let raw =
                    std::fs::read(&photo).map_err(|e| format!("Failed to read photo: {}", e))?;
                let name = photo
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("photo.jpg");
                tg.send_photo_in_thread(target_chat, thread_id, raw, name, &text)
                    .await?
            } else if let Some(file) = file_path {
                let raw =
                    std::fs::read(&file).map_err(|e| format!("Failed to read file: {}", e))?;
                let name = file
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("file.bin");
                tg.send_document(target_chat, raw, name, &text).await?
            } else if !text.trim().is_empty() {
                if plain {
                    tg.send_message(target_chat, &text).await?
                } else {
                    tg.send_rich_markdown_in_thread(target_chat, thread_id, &text, None)
                        .await?
                }
            } else {
                return Err("Provide --text, --file, or --photo".to_string());
            };

            println!(
                "{}",
                serde_json::json!({ "ok": true, "message_id": msg_id })
            );
            Ok(0)
        }
        Commands::TgWidget {
            html,
            width,
            height,
            caption,
            chat_id,
            thread_id,
        } => {
            let tg = TelegramClient::new(&cfg.telegram_bot_token)?;
            let target_chat = chat_id
                .or(cfg.owner_chat_id)
                .ok_or_else(|| "OWNER_CHAT_ID is not configured (or pass --chat-id)".to_string())?;
            let msg_id = tg
                .send_widget_in_thread(
                    target_chat,
                    thread_id,
                    &html,
                    width,
                    height,
                    caption.as_deref(),
                    None,
                )
                .await?;
            println!(
                "{}",
                serde_json::json!({ "ok": true, "message_id": msg_id })
            );
            Ok(0)
        }
        Commands::Remind {
            list,
            chat_id,
            spec,
        } => {
            let store = RemindersStore::new(cfg.reminders_file());
            if list || spec.is_empty() {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&store.list()).unwrap_or_default()
                );
                return Ok(0);
            }
            let target_chat = chat_id
                .or(cfg.owner_chat_id)
                .ok_or_else(|| "OWNER_CHAT_ID is not configured (or pass --chat-id)".to_string())?;
            let (due, body) = parse_reminder_spec(&spec.join(" "))?;
            let item = store.add(target_chat, due, body)?;
            println!("{}", serde_json::to_string(&item).unwrap_or_default());
            Ok(0)
        }
        Commands::Note {
            list,
            search,
            delete,
            voice,
            text,
        } => {
            let store = NotesStore::new(cfg.notes_file());
            if let Some(id) = delete {
                let removed = store.delete(id)?;
                if !removed {
                    return Err(format!("Note #{} not found", id));
                }
                println!("{}", serde_json::json!({ "ok": true, "deleted": id }));
                return Ok(0);
            }
            if let Some(query) = search {
                let matches = store.search(&query);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&matches).unwrap_or_default()
                );
                return Ok(0);
            }
            if list || text.is_empty() {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&store.list()).unwrap_or_default()
                );
                return Ok(0);
            }
            let source = if voice {
                NoteSource::Voice
            } else {
                NoteSource::Text
            };
            let item = store.add(&text.join(" "), source)?;
            println!("{}", serde_json::to_string(&item).unwrap_or_default());
            Ok(0)
        }
        Commands::Mind { action } => {
            let store = cfg.mind_store();
            run_mind_command(action, &store)
        }
    }
}
