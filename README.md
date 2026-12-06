# Veron

<p align="center">
  <img src="public/veron-icon.svg" alt="Veron Logo" width="96" height="96">
</p>

<p align="center">
  <strong>Native terminal multiplexer and AI agent orchestrator.</strong><br>
  Single binary: desktop window with persistent terminals, built-in browser, SSH VPS access,
  and phone remote control. Powered by Rust + React, zero telemetry, no external cloud dependencies.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Platform-Windows_%7C_Linux_%7C_macOS-blue?style=flat-square" alt="Platform">
  <img src="https://img.shields.io/badge/Rust-2021_Edition-orange?style=flat-square&logo=rust" alt="Rust">
  <img src="https://img.shields.io/badge/Frontend-React_19_%2B_Vite_8-61dafb?style=flat-square&logo=react" alt="React">
  <img src="https://img.shields.io/badge/Styles-Tailwind_CSS_4-38bdf8?style=flat-square&logo=tailwindcss" alt="Tailwind">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-emerald?style=flat-square" alt="License"></a>
</p>

---

## Overview

Veron is an all-in-one developer workspace designed to streamline local terminal workflows and remote server management. Inside a single window, Veron unifies:

- **Up to 6 terminal sessions** arranged in a responsive grid, retaining state, layout, and history when switching.
- **An integrated web browser** equipped with per-server profiles, anti-detect tuning, and traffic proxying.
- **SSH server management** featuring dual-pane file transfer, SFTP uploads, remote archive extraction, and reverse tunnels.
- **Background task scheduler** that wakes autonomous AI agents on remote servers and delivers status reports to Telegram.
- **Screen capture gallery** with automatic clipboard integration, preview metadata, and configurable storage retention policies.

A single compiled binary operates in two modes: as a native GUI desktop app (Tao + Wry WebView) and as a headless LAN server accessible from any mobile device or browser.

---

## Key Features

### Terminals & Multiplexing
- Flexible grid layout supporting 1 to 6 active panes with 1-click layout toggling and drag-and-drop splitters.
- Powered by xterm.js 6 with WebGL hardware acceleration, auto-fitting, 512 KB per-session scrollback buffer, and in-terminal search (`Ctrl+F`).
- Persistent terminal slots: changing layouts or navigating views never unmounts terminal instances or drops process state.
- Windows ConPTY and native Unix PTY on Linux/macOS; clean cascade process termination prevents orphan zombie processes.
- One-click session export to cleaned `.log` (ANSI stripped) or raw `.raw.log`.

### Workspaces & Git Isolation
- Workspace management with branch isolation using `git worktree` — run multiple AI coding agents simultaneously without branch collision.
- Switching workspaces automatically maps active terminal sessions to their respective worktrees.

### SSH & Remote VPS Management
- Public key authentication with automated `ed25519` key-pair generation and single-click remote deployment.
- Dual-pane file manager: local machine on one side, remote VPS on the other. Upload, download, package archives, and unpack on the remote server.
- Reverse port tunnels (`-R 127.0.0.1:{remote_port}:127.0.0.1:{local_port}`) binding to loopback only to avoid VPS network exposure.
- Dynamic SOCKS5 forwarding (`-D`) to route integrated browser traffic directly through remote hosts.

### Integrated Browser
- Child WebView: inspect local dev servers, browse documentation, or visit GitHub right next to your terminals.
- Isolated profiles per server, tabbed navigation, capture annotations, and one-click session data wiping.
- Anti-detect protection layer: User-Agent and platform spoofing, WebGL parameter masking, and hardware fingerprint randomization.
- WebRTC leak shield: blocks `RTCPeerConnection` to keep your real IP address hidden.
- Flexible traffic routing: direct, SOCKS5 proxy, or dedicated SSH tunnel.

### Task Scheduler & AI Orchestration
- Tokio-based cron engine persisting task definitions and reminders in `.veron/tasks.json`.
- Autonomous agent tasks: launches `agy` in headless mode on a remote VPS and captures the execution output.
- Telegram notification dispatcher: sends execution reports and alerts directly to your chat (configured via `.veron/settings.json`).

### Captures & Gallery
- Clipboard auto-ingest: pressing `Ctrl+V` with an image in your clipboard or dragging files in stores captures into `.veron/captures/` and inserts the local path into your command prompt.
- Gallery interface with thumbnails, metadata inspection, text search, and deletion.
- Enforced retention policies (default: 14 days and 512 MB maximum size) to prevent disk exhaustion.

### System Utilities & Mobile Remote
- Live port inspector: displays listening ports mapped to their corresponding terminal process trees.
- Bi-directional clipboard gateway between host and terminal sessions.
- Mobile LAN remote control: scan a QR code from your phone (`Ctrl+Shift+R`) to interact with sessions via touch controls from the couch.

### Design System & UI
- Semantic design token architecture (`surface`, `control`, `border`, `text`, `status`) strictly verified at build-time (`npm run check:tokens`).
- Dark monochrome aesthetics with custom accent color calibration and palette presets.
- Full bilingual UI support (English and Russian).

---

## Keyboard Shortcuts

| Action | Shortcut |
| :--- | :--- |
| New terminal session | `Ctrl+Shift+T` |
| Close active session | `Ctrl+Shift+W` |
| Switch pane focus | `Alt+1` … `Alt+6` |
| Maximize active pane | `Ctrl+Shift+M` |
| Search terminal buffer | `Ctrl+F` |
| Open / close settings | `Ctrl+,` |
| Mobile remote dialog | `Ctrl+Shift+R` |
| Paste screenshot from clipboard | `Ctrl+V` |
| Home view (terminals & workspaces) | ``Ctrl+` `` |
| Toggle integrated browser | `Ctrl+Shift+B` |

---

## Running Veron

### Desktop Application

```bash
./veron              # Linux / macOS
.\veron.exe          # Windows
```

### Headless Server

Run as a headless background daemon to connect from a phone, tablet, or secondary computer:

```bash
./veron --daemon --port 4567
```

By default, the server binds strictly to `127.0.0.1`. To allow access across your local Wi-Fi / LAN:

```bash
./veron --lan
```

### CLI Arguments

| Flag | Description | Default |
| :--- | :--- | :--- |
| `-p`, `--port <PORT>` | HTTP and WebSocket listening port | `4567` (or `PORT` env) |
| `-H`, `--host <HOST>` | IP address to bind to | `127.0.0.1` (or `HOST` env) |
| `--lan` | Bind to `0.0.0.0` for local network access | Disabled |
| `-t`, `--token <TOKEN>` | Bearer authentication token | Generated on start |
| `--no-auth` | Disable authentication (insecure dev mode) | Disabled |
| `-d`, `--daemon`, `--headless`, `--server-only` | Headless daemon without GUI window | Disabled |
| `-h`, `--help` | Print help information | — |

Supported environment variables: `PORT`, `HOST`, `VERON_TOKEN`.

---

## Security & Confinement

Because Veron provides remote terminal execution and filesystem access, security boundaries are strictly enforced:

- **Session Authentication Token**: A cryptographically random bearer token is generated at every launch. Desktop GUI instances receive it securely via `window.__VERON_TOKEN__`. In headless mode, the token is written to `.veron/session.token` with restricted `0600` permissions (`.veron/` folder set to `0700`). All `/api/*` and `/ws/*` endpoints require authentication.
- **Loopback Default**: Server binds to `127.0.0.1` by default. Network sharing requires `--lan` and explicit activation via the "Share on Wi-Fi" UI toggle; incoming non-loopback requests are dropped at the middleware layer when disabled. Allowed origins are locked to loopback, RFC1918 private subnets, and Tauri internal schemes.
- **Filesystem Confinement**: Local filesystem access through `/api/fs/*` is confined to paths inside `$HOME` and defined workspace roots. Directory traversal attempts (`..`) and symlink escapes are rejected.
- **Capture Hygiene**: Screenshots stored locally adhere to retention caps (14 days / 512 MB limit) configured via `VERON_CAPTURE_RETENTION_DAYS` and `VERON_CAPTURE_MAX_TOTAL_MB`.

---

## Building from Source

### Prerequisites

| Component | Required Version |
| :--- | :--- |
| Node.js | `^20.19.0` or `>=22.12.0` (Vite 8 requirement) |
| Rust | Stable toolchain (2021 edition) |
| Linux | WebKitGTK 4.1 and GTK 3 dev packages, X11 or Wayland |
| Windows | WebView2 Runtime (preinstalled on Windows 11) |

### Quick Build

```bash
node scripts/build.mjs          # Interactive build menu
node scripts/build.mjs --all    # Frontend + Rust release binary
node scripts/build.mjs --check  # Run cargo check and cargo test
```

### Manual Build

```bash
# 1. Install frontend dependencies
npm install

# 2. Build React frontend (typecheck, vite build, design token verification)
npm run build

# 3. Build native Rust release binary
cargo build --release --manifest-path src-tauri/Cargo.toml
```

The compiled binary will be placed at `src-tauri/target/release/veron` (or `veron.exe` on Windows).

---

## Contributing

Contributions are warmly welcome! Whether you are fixing bugs, proposing new features, improving documentation, or refining the UI, your help is appreciated.

### How to Contribute

1. **Fork the repository** and clone your fork locally.
2. **Create a topic branch**: `git checkout -b feat/my-feature` or `fix/my-bugfix`.
3. **Make your changes** following the codebase conventions:
   - Minimal blast radius and clean module separation.
   - Run verification checks before submitting:
     ```bash
     cargo fmt --manifest-path src-tauri/Cargo.toml
     cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
     cargo test --manifest-path src-tauri/Cargo.toml
     npm run verify
     ```
4. **Commit your changes** using [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `docs:`, `refactor:`).
5. **Open a Pull Request** against the `main` branch with a clear description of the motivation and changes.

---

## Attribution & Developer Credit

Veron is an open-source project created and actively developed by **[T58574](https://github.com/T58574)**.

If you use Veron, integrate it into your tools, review it in articles or videos, or build derivatives / forks, **please provide proper credit to the original author** by mentioning **[T58574](https://github.com/T58574)** and linking back to the official repository:

```text
Developed by T58574 — https://github.com/T58574/veron-agent-workspace
```

Your support, feedback, and attribution help the project grow!

---

## Documentation

| File | Description |
| :--- | :--- |
| [docs/EXEC_API.md](docs/EXEC_API.md) | One-shot `/api/exec` endpoint reference and reverse-tunnel token sync |
| [GLOSSARY.md](GLOSSARY.md) | Domain glossary: concepts, seams, and boundaries |
| [docs/branding/BRAND_GUIDELINES.md](docs/branding/BRAND_GUIDELINES.md) | Official brand assets and logo usage guidelines |

---

## License

This project is licensed under the MIT License — see the [LICENSE](LICENSE) file for details.
