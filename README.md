<p align="center">
  <img src="public/veron-icon.svg" alt="Veron Logo" width="88" height="88">
</p>

<h1 align="center">Veron</h1>

<p align="center">
  <strong>Native Rust terminal multiplexer &amp; AI agent workspace for Windows.</strong><br>
  Multi-pane ConPTY terminals, git worktree isolation, built-in browser, SSH/SFTP manager,
  mobile LAN remote control, and an optional Linux VPS Telegram bridge (<code>veron-bridge</code>).
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011-0078d4?style=flat-square" alt="Windows 10/11">
  <img src="https://img.shields.io/badge/Rust-2021-orange?style=flat-square&logo=rust" alt="Rust">
  <img src="https://img.shields.io/badge/Frontend-React%2019%20%2B%20Vite%208-61dafb?style=flat-square&logo=react" alt="React 19 + Vite 8">
  <img src="https://img.shields.io/badge/Zero%20Telemetry-Local%20First-10b981?style=flat-square" alt="Local First">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-64748b?style=flat-square" alt="MIT License"></a>
</p>

---

<img width="1708" height="1025" alt="изображение" src="https://github.com/user-attachments/assets/2780daf1-a456-472b-9447-13f907c80c2c" />


## Why Veron

Running several CLI coding agents, local dev servers, and remote SSH sessions usually turns into a pile of disconnected windows and browser tabs. Veron puts the whole workflow into a single local binary (Rust + Tao/Wry WebView2 + React):

- Run up to **6 persistent terminal panes** side by side without dropping process state when switching views.
- Isolate parallel coding agents on separate branches with built-in **`git worktree`** workspaces.
- Inspect local apps or remote services inside an **embedded WebView browser** with per-server profiles and SOCKS5/SSH routing.
- Manage remote Linux servers over **SSH/SFTP** with dual-pane file transfer, pinned config editing, and reverse SSH tunnels.
- Control your desktop sessions from your phone over **LAN (QR code)** or remotely via **[veron-bridge](https://github.com/T58574/veron-bridge)** on a Linux VPS.

No cloud account, no telemetry, no external backend required.

---

## Platform Support

| Component | Windows 10 / 11 | Linux | macOS |
| :--- | :--- | :--- | :--- |
| **Veron Desktop App** (`src-tauri/`) | **Supported** (primary target, daily-driven) | Experimental (untested) | Untested |
| **veron-bridge Daemon** ([separate repo](https://github.com/T58574/veron-bridge)) | Not targeted | **Supported** (systemd VPS daemon) | Untested |

> The desktop app uses Windows ConPTY, WebView2, and Windows system tray integration (`tray-icon`). Unix PTY code paths exist in the backend, but Linux and macOS desktop builds are not actively tested yet.

---

## Key Features

### Terminal Multiplexer, Detached Daemon & Session Restore
- **1 to 6 persistent panes** with instant layout switching, drag-and-drop splitters, and pane maximize (`Ctrl+Shift+M`).
- **Detached background daemon & tray persistence**: closing or hiding Veron to the system tray (or restarting the GUI) keeps all live terminals and dev services running uninterrupted; reopening re-attaches immediately.
- **Encrypted session restore**: tracks live working directories (OSC 7 / OSC 9;9), saves encrypted compressed scrollback snapshots, and offers one-click re-run pills for restored commands across full quits, updates, or OS reboots.
- **WebView2 crash auto-recovery**: detects `ProcessFailed` events and rebuilds the UI WebView automatically without white-screen lockups or dropping terminal sessions.
- **xterm.js 6 + WebGL** rendering, 512 KB scrollback buffer per session, in-terminal search (`Ctrl+F`), and one-click `.log` / `.raw.log` export.
- **Git worktree workspaces**: spin up isolated branches so multiple AI coding agents can edit the same repo in parallel without stepping on each other.
- **Clean process teardown**: cascading process-tree termination prevents orphaned shells and zombie child processes.

### SSH, SFTP & Server Management
- **Ed25519 key management**: generate and deploy SSH keys directly from the UI.
- **Dual-pane file manager**: browse local and remote directories side by side, transfer files, pack and extract archives remotely.
- **Pinned configs & systemd editor**: pin frequently edited local or remote config files (CodeMirror 6 editor with YAML/JSON/Markdown highlighting) and inspect/restart systemd services.
- **Reverse SSH tunnels** (`-R 127.0.0.1:<remote>:127.0.0.1:<local>`) bound strictly to loopback, plus dynamic SOCKS5 (`-D`) forwarding.

### Embedded Browser
- Native child WebView right next to your terminals for inspecting local dev servers, docs, or dashboards.
- Isolated profiles per server, tabbed navigation, one-click data wipe, WebRTC leak protection, and configurable routing (direct, SOCKS5 proxy, or SSH tunnel).

### Mobile Remote, Captures & `veron-bridge`
- **LAN phone control**: press `Ctrl+Shift+R` to scan a QR code and drive your terminal sessions from a phone browser with touch controls.
- **Capture infographic & short-TTL auto-cleanup**: paste screenshots (`Ctrl+V`) or drag files into `<data_dir>/captures/` with automatic path insertion, WebP compression savings stats, 7-day activity chart, and automatic TTL cleanup (`24h` default, selectable `1h`–`7d`) both locally and on configured remote SSH servers.
- **Seamless in-app auto-updater**: checks GitHub Releases `latest.json`, downloads updates with live progress, verifies SHA-256 (and optional Ed25519 signature), and updates with one-click restart.
- **Live port inspector**: view active listening ports mapped to their terminal process trees.
- **[veron-bridge](https://github.com/T58574/veron-bridge)** (optional Linux companion repo): standalone Rust Telegram Bot API daemon for a Linux VPS that connects back to Veron over the reverse tunnel for remote screenshots, clipboard access, PowerShell execution, notes, reminders, voice transcription, and AI agent threads.

### Interface
- Monochrome dark UI with customizable accent presets and bilingual interface (**English** and **Russian**).
- Semantic design tokens enforced at build time (`npm run check:tokens`).

---

## Quick Start (Windows)

### Download Installer (Recommended)

Download **`Veron-<version>-x64-setup.exe`** (or the portable `.zip`) from [GitHub Releases](https://github.com/T58574/veron-workspace/releases/latest) and run the installer. It installs per-user under `%LOCALAPPDATA%\Veron` (no admin rights required) with Start Menu / Desktop shortcuts and a standard Windows Uninstaller.

### Prerequisites

| Tool | Requirement |
| :--- | :--- |
| Windows | Windows 10 / 11 with WebView2 Runtime (preinstalled on Windows 11) |
| Rust | Stable toolchain (2021 edition) |
| Node.js | `^20.19.0` or `>=22.12.0` (Vite 8 requirement) |

### Build from Source

```powershell
# Install frontend dependencies
npm install

# Build frontend + native Rust release binary
node scripts/build.mjs --all
```

Or run the steps manually:

```powershell
npm run build
cargo build --release --manifest-path src-tauri/Cargo.toml
```

The single-file binary is built at `src-tauri\target\release\veron.exe`.

### Running Veron

```powershell
# Desktop GUI (default)
.\veron.exe

# Headless background server (loopback only)
.\veron.exe --daemon --port 4567

# Allow LAN access (phone / tablet on the same Wi-Fi)
.\veron.exe --lan
```

### CLI Flags

| Flag | Description | Default |
| :--- | :--- | :--- |
| `-p`, `--port <PORT>` | HTTP and WebSocket port | `4567` (or `PORT` env) |
| `-H`, `--host <HOST>` | Bind address | `127.0.0.1` (or `HOST` env) |
| `--data-dir <DIR>` | Override canonical data directory | `%LOCALAPPDATA%\Veron\data` |
| `--lan` | Bind to `0.0.0.0` for local network access | Off |
| `-t`, `--token <TOKEN>` | Bearer authentication token | Random per launch |
| `--no-auth` | Disable auth (local dev only) | Off |
| `-d`, `--daemon`, `--headless`, `--server-only` | Run without desktop GUI window | Off |
| `--standalone` | Run server and GUI in a single process | Off |
| `--minimized`, `--tray` | Start hidden in system tray | Off |
| `--reverse-tunnel` | Start configured reverse SSH tunnel automatically | Off |

Environment variables: `PORT`, `HOST`, `VERON_TOKEN`, `VERON_DATA_DIR`, `VERON_CAPTURE_RETENTION_DAYS`, `VERON_CAPTURE_MAX_TOTAL_MB`.

> **Portable mode:** place an empty `veron.portable` file next to `veron.exe` to keep all encrypted state, captures, and logs in `<exe_dir>\data\`.

---

## Keyboard Shortcuts

| Action | Shortcut |
| :--- | :--- |
| New terminal session | `Ctrl+Shift+T` |
| Close active session | `Ctrl+Shift+W` |
| Focus pane 1..6 | `Alt+1` .. `Alt+6` |
| Maximize active pane | `Ctrl+Shift+M` |
| Search terminal scrollback | `Ctrl+F` |
| Toggle embedded browser | `Ctrl+Shift+B` |
| Mobile LAN remote (QR) | `Ctrl+Shift+R` |
| Home view | ``Ctrl+` `` |
| Settings | `Ctrl+,` |
| Paste clipboard image as path | `Ctrl+V` |

---

## Security Model

Because Veron exposes local PTY execution and filesystem operations to its UI and optional LAN clients, access and persisted state are locked down by default (see [SECURITY.md](SECURITY.md)):

- **Transparent at-rest encryption & strict ACLs**: state files (`settings.json`, `servers.json`, `workspaces.json`, `configs.json`, `capture-stats.json`, and `session-snapshot.json`) are encrypted with `AES-256-GCM` (`VRN1`) backed by Windows DPAPI (no master-password prompt) and protected with owner-only NTFS DACLs (`0700`/`0600` on Unix and remote SSH servers).
- **Short-TTL capture auto-cleanup**: screenshots expire automatically (default `24h`) both locally and on remote SSH servers.
- **Per-session bearer token**: generated cryptographically on every launch and checked in constant time on all `/api/*` and `/ws/*` routes.
- **Loopback by default**: binds to `127.0.0.1`. LAN requests are blocked at the middleware layer unless `--lan` and the UI Wi-Fi toggle are explicitly enabled.
- **Filesystem confinement**: `/api/fs/*` is restricted to `$HOME` and configured workspace roots; `..` traversal and symlink escapes are rejected.
- **Verified auto-updates**: downloaded updates verify SHA-256 checksums and optional Ed25519 signatures before execution.

---

## Documentation

| Document | Contents |
| :--- | :--- |
| [AGENTS.md](AGENTS.md) | Onboarding guide for AI coding agents (install, API auth, architecture, contributing) |
| [docs/API.md](docs/API.md) | Full HTTP & WebSocket API reference |
| [docs/EXEC_API.md](docs/EXEC_API.md) | One-shot `/api/exec` endpoint & reverse-tunnel token sync |
| [SECURITY.md](SECURITY.md) | Security model, encryption, ACLs, and vulnerability reporting |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Development setup, verification checklist, and PR guidelines |
| [CHANGELOG.md](CHANGELOG.md) | Release history and upcoming changes |
| [GLOSSARY.md](GLOSSARY.md) | Domain concepts, module seams, and invariants |
| [T58574/veron-bridge](https://github.com/T58574/veron-bridge) | Companion Linux VPS Telegram bot daemon & CLI (separate repository) |
| [docs/branding/BRAND_GUIDELINES.md](docs/branding/BRAND_GUIDELINES.md) | Brand assets and logo guidelines |

---

## Contributing

Issues and pull requests are welcome. Before opening a PR, run the verification suite:

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
npm run verify
```

Use [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `docs:`, `refactor:`).

---

## License

MIT. See [LICENSE](LICENSE).
