# veron-bridge

Standalone Rust Telegram bot daemon and CLI bridge for [Veron](../README.md) reverse tunnels.

## Capabilities

- **Agent & Fast Chat**: Streams `agy` (`stream-json`) with persistent per-thread sessions, model/effort selection, live progress HUD, abort support, and an optional Groq fast-chat mode (`/mode`).
- **Media & Voice**: Handles incoming photos, documents, captions, reply-to context, and voice/audio transcription via Groq Whisper (`GROQ_API_KEY`).
- **Threads & Topics**: Named dialog threads (`/threads`) plus isolated Telegram forum topic sessions (`message_thread_id`).
- **Observability & Limits**: Per-model daily token usage tracking, configurable daily token budgets and execution timeouts (`/limits`), plus live VPS CPU/RAM/disk/uptime telemetry (`/status`).
- **Notes & Reminders**: Structured text/voice notes (`/note`, `/notes`) with pagination and search, plus zero-token reminders (`/remind`, `/reminders`) with inline snooze buttons (`+15m`, `+1h`, tomorrow `10:00`).
- **Windows PC Control**: Interactive `/veron` dashboard for tunnel status, active terminal sessions, live screenshots (`/screen`), clipboard read/write (`/clip`), PowerShell execution (`/pc`), and launching apps/URLs (`/open`).

## Telegram Commands

| Command | Purpose |
| :--- | :--- |
| `/status` | Console hub + live VPS telemetry |
| `/mode` | Switch chat engine (`AGY` / `GROQ`) |
| `/limits` | Daily token usage, budget & timeout controls |
| `/threads` | Switch, create, reset, or delete named dialog threads |
| `/new` | Reset active thread session |
| `/cancel` | Abort active agent request |
| `/model` | Show or switch agent model |
| `/effort` | Switch reasoning effort (`low` / `medium` / `high`) |
| `/veron` | Veron PC dashboard (tunnel, sessions, clipboard) |
| `/clip` | Read or write Windows PC clipboard |
| `/screen` | Capture live Windows PC screenshot |
| `/pc` | Run PowerShell on Windows PC |
| `/open` | Open URL or desktop app on Windows PC |
| `/note` | Save a text or voice note |
| `/notes` | Browse, search, or delete notes |
| `/remind` | Schedule a zero-token reminder (`30m`, `2h`, `18:30`, `YYYY-MM-DD HH:MM`) |
| `/reminders` | Open reminders queue |
| `/help` | Command reference |

## CLI Subcommands

```bash
veron-bridge daemon                          # Run Telegram long-polling + reminders daemon
veron-bridge veron-status                    # Check reverse tunnel status (JSON)
veron-bridge pc-exec "<PowerShell>"          # Run PowerShell on Windows PC
veron-bridge pc-open "<url_or_path>"         # Open URL or app on Windows PC
veron-bridge pc-screen [--out <file>] [--tg] # Capture Windows PC screenshot
veron-bridge pc-clip [text...]               # Read or write Windows PC clipboard
veron-bridge tg-send --text "..."            # Send text, --photo, or --file to Telegram
veron-bridge remind "30m check build"        # Schedule reminder (or --list)
veron-bridge note "idea"                     # Save note (--list, --search <q>, --delete <id>)
```

## Configuration (`~/.config/veron-bridge/.env`)

Create the config file with `0600` permissions:

| Variable | Required | Default | Notes |
| :--- | :--- | :--- | :--- |
| `TELEGRAM_BOT_TOKEN` | Yes (daemon/tg-send) | — | Bot token from BotFather |
| `ALLOWED_USER_IDS` | Yes (daemon) | empty (fail-closed) | Comma-separated numeric Telegram user IDs |
| `OWNER_CHAT_ID` | Recommended | first allowed ID | Default chat for CLI notifications/reminders |
| `VERON_HOST` | No | `127.0.0.1` | Loopback-only (`127.0.0.1`, `localhost`, `::1`) |
| `VERON_PORT` | No | `4567` | Reverse tunnel port (or `tunnel.port` file) |
| `VERON_TOKEN` / `VERON_TOKEN_FILE` | No | `~/.veron/session.token` | Bearer token for Veron HTTP API |
| `AGY_BIN` / `AGY_WORKDIR` | No | auto-detected / `$HOME` | Path to `agy` CLI and working directory |
| `AGY_MODEL` / `AGY_EFFORT` | No | default / `medium` | Default agent model and effort |
| `AGY_TIMEOUT_SECS` | No | `600` | Per-turn agent timeout |
| `AGY_DAILY_TOKEN_LIMIT` | No | `0` (unlimited) | Soft daily token budget warning threshold |
| `GROQ_API_KEY` | No | — | Enables Whisper voice transcription & `/mode groq` |
| `GROQ_CHAT_MODEL` / `GROQ_WHISPER_MODEL` | No | `llama-3.3-70b-versatile` / `whisper-large-v3-turbo` | Groq model overrides |

## Build, Test & Local Deploy

```bash
cargo fmt --manifest-path veron-bridge/Cargo.toml -- --check
cargo clippy --manifest-path veron-bridge/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path veron-bridge/Cargo.toml
cargo build --release --manifest-path veron-bridge/Cargo.toml

# Atomic install + restart user systemd service
cp veron-bridge/target/release/veron-bridge ~/.local/bin/veron-bridge.tmp
mv ~/.local/bin/veron-bridge.tmp ~/.local/bin/veron-bridge
systemctl --user restart veron-bridge.service
```

## Security Invariants

- **Fail-closed authorization**: `ALLOWED_USER_IDS` must contain numeric Telegram IDs; empty allowlist rejects all updates.
- **Loopback-only Veron client**: `VERON_HOST` rejects non-loopback hosts and disables HTTP proxies (`.no_proxy()`).
- **No secret leakage**: Telegram bot tokens are redacted from HTTP transport errors before logging or replying.
- **Private persistence**: State, usage, notes, and reminders are written atomically with `0600` file and `0700` directory permissions on Unix.
