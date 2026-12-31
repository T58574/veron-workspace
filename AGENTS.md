# AGENTS.md — AI Agent Onboarding Guide for Veron

This repository contains **Veron** (Windows-first native Rust terminal multiplexer & AI workspace). Its optional Linux VPS Telegram & reverse-tunnel companion lives in a separate repository: **[T58574/veron-bridge](https://github.com/T58574/veron-bridge)**.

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
The optional Linux VPS daemon and CLI (`veron-bridge` / `veron-mind`) is maintained in **[T58574/veron-bridge](https://github.com/T58574/veron-bridge)**.

---

## 2. Interacting with a Running Veron Instance

Veron exposes a loopback-only HTTP + WebSocket API on `http://127.0.0.1:4567` (configurable via `--port` / `PORT`).

1. **Authenticate** with the per-session bearer token:
   - Local desktop: read `<data_dir>/session.token` (`%LOCALAPPDATA%\Veron\data\session.token` on Windows).
   - Remote VPS over Veron's reverse SSH tunnel (`-R 127.0.0.1:<port>:127.0.0.1:<local_port>`): read `~/.veron/token` and the active port from `~/.veron/tunnel_port` (fallback `4567`).
   - Send `Authorization: Bearer <TOKEN>` (or `X-Veron-Token: <TOKEN>`).
2. **One-shot command execution on the user's Windows PC:**
   Use `POST /api/exec` (see [docs/EXEC_API.md](docs/EXEC_API.md)) or `veron-bridge pc-exec "<PowerShell>"` when `veron-bridge` is installed.
3. **Agent PC Control & Browser MCP (`veron-pc` / `veron-browser`):**
   - From **Settings → Agent Control**, Veron provisions `veron-pc` (`veron-bridge mcp`) and `veron-browser` (`veron-bridge playwright-mcp`) into `~/.gemini/config/mcp_config.json` on the dev VPS and optionally writes marked guidance into `~/.gemini/config/GEMINI.md` (`<!-- veron:mcp:begin -->`).
   - Prefer `veron-browser` accessibility snapshots (`browser_snapshot`) over screenshots for web automation; use `pc_screenshot` + `coord_space: "capture"` for native desktop apps and `pc_type` for Unicode text.
   - If a control endpoint returns `403` (disabled toggle or global kill-switch), stop and ask the user to re-enable it rather than bypassing via `pc_exec`.
4. **Full HTTP & WebSocket API:**
   See [docs/API.md](docs/API.md) for sessions, workspaces, captures, file transfers, settings, Agent Control, CDP proxy, and updater endpoints.
5. **Detached daemon lifecycle:**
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
```

### Commit & Privacy Hygiene
- Follow **Conventional Commits** in English: `type(scope): imperative summary` (e.g., `feat(updater): add portable self-replace flow`, `fix(session): migrate legacy resources data dir`).
- Make atomic commits and inspect `git diff --cached` before committing — never run blind `git add -A`.
- Never commit secrets, `.env` files, personal usernames, absolute user-home paths, hostnames, internal IPs, or temporary debug files.

---

## 6. Versioning & Releases

Releases are **automated after green CI on push to `main`** via [.github/workflows/auto-release.yml](.github/workflows/auto-release.yml) (`workflow_run` on `CI`):

- **Do NOT manually bump versions or push `vX.Y.Z` tags** to trigger a release. Pushing a tag alone does **not** run [.github/workflows/release-windows.yml](.github/workflows/release-windows.yml) (it only accepts `workflow_call` and `workflow_dispatch`).
- Docs-only commits (`**.md`, `docs/**`) are ignored by [ci.yml](.github/workflows/ci.yml) and therefore do not trigger CI or auto-release.
- On a passing push `CI` run on `main`, `auto-release.yml` checks that `HEAD` is still the tip of `main`, runs `scripts/bump-version.mjs --auto`, commits `chore(release): bump version to <X.Y.Z>`, tags `v<X.Y.Z>`, and builds/publishes the Windows installer and Linux bridge.
- `auto-release.yml` **skips** a push when:
  - the `HEAD` commit subject starts with `chore(release):`,
  - the `HEAD` commit message contains `[skip release]`, `[no release]`, or `[skip ci]`, or
  - `HEAD` already has a `vX.Y.Z` tag.
- Use `[skip release]` in the commit body for docs, formatting, or follow-up cleanup commits that should not cut a new release.
- Always pull/rebase `origin/main` **before** pushing, and pass `npm run verify` + `cargo fmt --check` locally so the auto-release does not build from a failing commit or get triggered by a merge commit.
- If a specific commit/tag genuinely needs a manual build without auto-bumping, run `release-windows.yml` via `workflow_dispatch` (or `gh workflow run release-windows.yml`).
