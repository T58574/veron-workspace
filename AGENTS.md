# AGENTS.md — AI Agent Onboarding Guide for Veron

This repository contains **Veron** (Windows-first native Rust terminal multiplexer & AI workspace) and **`veron-bridge`** (optional companion Linux VPS Telegram & reverse-tunnel CLI/daemon).

Use this guide when you are an AI coding agent asked to install Veron for a user, interact with a running Veron instance, or contribute features and fixes to the repository.

---

## 1. Installing Veron for Your User

### Option A: Prebuilt Windows Installer (Recommended)
1. Download `Veron-<version>-x64-setup.exe` from GitHub Releases (`releases/latest`).
2. Run interactively or silently:
   ```powershell
   .\Veron-<version>-x64-setup.exe /S
   ```
   Per-user installation goes to `%LOCALAPPDATA%\Veron` (no admin rights required).
3. Veron stores all persistent state in the canonical data directory:
   - **Installed mode (default):** `%LOCALAPPDATA%\Veron\data\` (Windows) or `~/.local/share/veron/` (Linux/macOS).
   - **Portable mode:** create an empty `veron.portable` marker file next to `veron.exe`, and state lives in `<exe_dir>\data\`.
   - **Custom override:** pass `--data-dir <PATH>` or set `VERON_DATA_DIR`.

### Option B: Portable ZIP
Extract `Veron-<version>-x64-portable.zip`, place an empty `veron.portable` file beside `veron.exe` if you want self-contained state, and run `.\veron.exe`.

### Option C: Build from Source (Windows 10/11)
Prerequisites: Node.js `>=22.12` (or `^20.19`), Rust stable toolchain (`rustfmt`, `clippy`), WebView2 Runtime (preinstalled on Windows 11).

```powershell
npm ci
npm run build
cargo build --release --manifest-path src-tauri/Cargo.toml
```

The single-file binary is produced at `src-tauri\target\release\veron.exe` (frontend assets from `dist/` are embedded via `rust-embed`).

### Linux Companion (`veron-bridge`)
See [veron-bridge/README.md](veron-bridge/README.md) for installing the optional Linux VPS daemon/CLI (`cargo build --release --manifest-path veron-bridge/Cargo.toml`).

---

## 2. Interacting with a Running Veron Instance

Veron exposes a loopback-only HTTP + WebSocket API on `http://127.0.0.1:4567` (configurable via `--port` / `PORT`).

1. **Authenticate** with the per-session bearer token:
   - Local desktop: read `<data_dir>/session.token` (`%LOCALAPPDATA%\Veron\data\session.token` on Windows).
   - Remote VPS over Veron's reverse SSH tunnel (`-R 127.0.0.1:4567:127.0.0.1:4567`): read `~/.veron/token`.
   - Send `Authorization: Bearer <TOKEN>` (or `X-Veron-Token: <TOKEN>`).
2. **One-shot command execution on the user's Windows PC:**
   Use `POST /api/exec` (see [docs/EXEC_API.md](docs/EXEC_API.md)) or `veron-bridge pc-exec "<PowerShell>"` when `veron-bridge` is installed.
3. **Full HTTP & WebSocket API:**
   See [docs/API.md](docs/API.md) for sessions, workspaces, captures, file transfers, settings, and updater endpoints.
4. **Detached daemon lifecycle:**
   By default (`daemon_mode_enabled: true`), the backend runs as `veron.exe --daemon` and survives closing or restarting the desktop GUI window. Use `POST /api/system/shutdown` only when you intentionally want to snapshot sessions and stop the daemon.

---

## 3. Repository Architecture & Key Seams

| Path | Ownership |
| :--- | :--- |
| `src/` | React 19 + TypeScript + Vite 8 + Tailwind v4 frontend (`xterm.js` 6, CodeMirror 6) |
| `src/services/api/` | Typed HTTP client modules (`system.ts`, `sessions.ts`, `captures.ts`, `updater.ts`, etc.) |
| `src/i18n/` | Bilingual **English** and **Russian** UI strings (`types.ts`, `translations.ts`) |
| `src-tauri/src/main.rs` | CLI parsing, single-instance probe, detached daemon orchestration, `tao`/`wry` window & tray, WebView2 crash auto-recovery |
| `src-tauri/src/win_platform.rs` | Windows AppUserModelID, DPAPI wrappers, owner-only NTFS DACL / Unix `0700`/`0600`, WebView2 `ProcessFailed` hook |
| `src-tauri/src/crypto.rs` | `StateVault` — transparent `AES-256-GCM` (`VRN1`) encryption at rest wrapped by DPAPI (Windows) or `0600` key file (Unix) |
| `src-tauri/src/logging.rs` | Rotating file logger (`<data_dir>/logs/veron.log`, 5 MiB x 3) |
| `src-tauri/src/updater.rs` | In-app auto-updater (`latest.json`, streaming progress, SHA-256 + optional Ed25519 verification, NSIS/portable apply) |
| `src-tauri/src/session/` | `VeronPaths` + legacy migration, encrypted storage, `SessionManager`, OSC 7/9;9 CWD tracking, capture stats & TTL retention, encrypted session snapshots |
| `src-tauri/src/server/` | Axum router, constant-time bearer auth, `lan_guard`, REST handlers, WebSocket terminal stream, detached GUI bridge |
| `packaging/windows/veron.nsi` | NSIS per-user installer (`/S /RESTART` support for auto-updater) |
| `veron-bridge/` | Standalone Rust Telegram + reverse-tunnel daemon & CLI |

Read [GLOSSARY.md](GLOSSARY.md) before renaming concepts or introducing new state files.

---

## 4. Recipe: Adding a Feature to Veron

1. **Backend route & state (`src-tauri/src/`):**
   - Put persistent state through `StateVault` / `session::storage::{read_json_encrypted, write_json_encrypted}` — never store configs or tokens in unencrypted plaintext under CWD.
   - Register routes in `src-tauri/src/server/mod.rs` and implement handlers under `src-tauri/src/server/handlers/`.
   - Remember that the backend may run in a detached daemon (`state.browser_proxy` is `None`); use `state.send_browser_event(...)` and `state.has_gui()` instead of touching `browser_proxy` directly.
2. **Frontend client & UI (`src/`):**
   - Add request/response types in `src/types.ts` and API wrappers in `src/services/api/`.
   - Use semantic CSS tokens from `src/index.css` — `npm run build` runs `scripts/check-tokens.mjs` and fails on unknown custom utility classes.
   - Add **both English and Russian** strings to `src/i18n/types.ts` and `src/i18n/translations.ts` (`translations.test.ts` enforces 100% key parity).
3. **Update docs:**
   - Document any new endpoint in [docs/API.md](docs/API.md), domain terms in [GLOSSARY.md](GLOSSARY.md), and user-visible changes under `[Unreleased]` in [CHANGELOG.md](CHANGELOG.md).

---

## 5. Verification Gates & Commit Rules

Run all relevant checks before committing or opening a PR:

```bash
# Frontend: typecheck tests, Vitest, oxlint, TypeScript build, Vite bundle, token check
npm run verify

# Desktop Rust (Windows primary target)
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml

# Bridge Rust (Linux)
cargo fmt --manifest-path veron-bridge/Cargo.toml --check
cargo clippy --manifest-path veron-bridge/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path veron-bridge/Cargo.toml
```

### Commit & Privacy Hygiene
- Follow **Conventional Commits** in English: `type(scope): imperative summary` (e.g., `feat(updater): add portable self-replace flow`, `fix(session): migrate legacy resources data dir`).
- Make atomic commits and inspect `git diff --cached` before committing — never run blind `git add -A`.
- Never commit secrets, `.env` files, personal usernames, absolute user-home paths, hostnames, internal IPs, or temporary debug files.
