# Changelog

All notable changes to Veron are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [3.2.0] - 2026-12-31

### Added

- **overlay:** Redesigned DPI-aware voice dictation preview pill and agent mode indicators (`observe` / `control`) with crisp offscreen rendering and automatic placement near the mouse cursor.
- **voice:** Added TinyLID single-language decoding when multiple languages are enabled and preserved explicit language order during recognition.

### Changed

- **ui:** Moved the quota telemetry strip into the terminal pane header, unboxed the wide header strip, and refined shell chrome (`AppRail`, `TopBar`, `TerminalHeader`).
- **voice:** Replaced native `<select>` controls in Settings → Voice with custom dropdowns and redesigned language toggle chips.
- **ci:** Switched releases to manual `v*` tag triggers and documented the Windows local build/test loop in `AGENTS.md`.

## [3.1.2] - 2026-12-31

### Changed

- **agy:** Moved the 3-bar context and quota strip (`CTX` | `5h` | `7d`) back out of the global TopBar and into individual SSH terminal panes (only rendered for live SSH sessions) so each bar clearly belongs to its pane.
- **voice:** Switched TinyASR dictation from live keystroke diff streaming to preview-then-insert (live preview in the compact overlay pill, single paced UTF-16 `SendInput` insertion after release) and suppressed full-screen edge glow strips during dictation.
- **voice:** Changed default `en-ru-uk` recognition languages from `auto` to `ru,en` and replaced the single-language dropdown with per-pack language toggle chips.
- **updater:** Added a shared reactive updater store and inline update actions (download, live progress bar, release notes, and Update & Restart) directly inside Settings → General so manual checks no longer wait for the top banner to poll.

### Fixed

- **voice:** Reworked the Win32 `WH_KEYBOARD_LL` Push-to-Talk hook to be lock-free, use live `GetAsyncKeyState` modifier checks, never swallow standalone modifiers or chords (`Alt+Shift`, `Ctrl+Shift`, `Shift+Backquote`), replay quick taps (<180 ms) on non-modifier triggers, and avoid committing standalone modifiers prematurely in the hotkey recorder.
- **updater:** Preserved an already-downloaded `ready` update state when re-checking the same release version instead of forcing a re-download.

## [3.1.1] - 2026-12-31

### Changed

- Maintenance release.

## [3.1.0] - 2026-12-31

### Added

- **voice:** Local real-time voice input & transcription via `TelegramMessenger/TinyASR` (`en-ru-uk` and 9 additional INT4 packs + Silero VAD + `tinylid`). Automatically downloads from HuggingFace when enabled in Settings → Voice, supports a configurable global Push-to-Talk hotkey (`RightCtrl`, `F8`, `Ctrl+Space`, etc., or interactive key recorder), streams live diff-based text via `SendInput` into Veron terminals or any background Windows application, and displays a click-through on-screen indicator pill.
- **terminal:** Instant non-destructive local predictive echo overlay for SSH sessions (`Auto (SSH)` / `Always` / `Off` in Settings → Terminal). Renders keystrokes immediately in a lightweight overlay synced with the smooth cursor without mutating the xterm buffer, reconciles against authoritative server output, and auto-suppresses on passwords, alternate screens, and TUIs.
- **agy:** Moved the quota indicator to the window TopBar with 3 compact inline bars (`CTX` | `5h` | `7d`), removed the inline `"7d limits"` text, and added a hover popover with token breakdown, active session switcher, and 5h/7d reset timers.

### Fixed

- **agy:** Fixed per-session context binding by reading top-level entries from `conversation_summaries.db` (matching exact normalized `workspace_uris` instead of scanning `brain/` mtimes and picking subagent logs) and passing live OSC 7 CWDs from each pane.
- **core:** Fixed false-positive SSH disconnect kills, ZIP bomb header-size bypasses and symlink escapes, ephemeral `StateVault` quarantining valid encrypted files, missing updater SHA-256 enforcement and stuck `installing` state, multipart upload truncation and temp-file cancellation races, reverse-tunnel token exposure in CLI args, blocking sync handlers, exec-timeout grandchild orphans, stale WebSocket reconnect races, `DECSCUSR` CSI hijacking, and polling/timer cleanup issues.

## [3.0.1] - 2026-12-27

### Added

- **updater:** Auto-download updates and prompt restart modal

  Start downloading available updates in the background automatically and show a restart confirmation dialog once verified.

- **control:** Add screen-edge glow strips to activity overlay

  Port the 4-strip click-through topmost glow (WDA_EXCLUDEFROMCAPTURE) from veron-eye, enabled by default and toggleable via /api/control/overlay.

### Fixed

- **control:** Enter per-monitor DPI context in UI Automation

  Match physical coordinates used by screen capture and mouse input on scaled displays (e.g. 1.25x).

## [3.0.0] - 2026-12-27

### Added

- **control:** Add batch, overlay, apps.json UI, fs read-lines, per-pane AGY, and diagnostic logger

- **control:** Add native launch, semantic vision APIs, and terminal quota bar

  - Add native app launcher (/api/control/launch) and window ops (/api/control/windows/op) without PowerShell scripts, supporting optional <data_dir>/apps.json aliases.
  - Port UI Automation, WinRT OCR, semantic /sense with Set-of-Mark and click-mark, template matching (/find-image), and in-memory frame diffing (/snap-diff, /click-and-diff) under Veron Bearer auth, capability gates, kill-switch, and audit log.
  - Add server-cached /api/agy/telemetry and /api/agy/usage endpoints (48 KiB tail seek, 15s context / 180s quota TTL) and a deduplicated slim TerminalQuotaBar with weekly limits popover on hover.

### Changed

- **assets:** Move VERON.svg wordmark into src/assets

- **deps:** Upgrade npm and Cargo dependencies

- **ui:** Overhaul header, auto-grid, remote, file cache, bridge UI, and drop browser/shortcuts

## [0.2.6] - 2026-12-19

### Added
- **VirusTotal Release Scanning:** Release workflows now look up and upload downloadable binaries (`.exe`, `.zip`, `.tar.gz`) to VirusTotal API v3 when `VIRUSTOTAL_API_KEY` is configured, pacing requests for the free tier and never blocking releases on API outages or rate limits.
- **Structured Release Notes:** Replaced bare compare-link GitHub Release notes with categorized changelog sections, full commit descriptions, download sizes, SHA-256 verification tables, VirusTotal report links, and a populated `latest.json` summary for the in-app updater.

### Fixed
- **Changelog Promotion (`bump-version.mjs`):** Fixed a multiline regex bug that treated non-empty `[Unreleased]` sections as empty and injected duplicate headings with raw commit subjects.

## [0.2.5] - 2026-12-19

### Added
- **Auto-Provisioned Agent Instructions (`GEMINI.md`):** Installing/updating `veron-bridge` or provisioning Agent Control MCP now optionally writes/updates marker-fenced instruction sections (`<!-- veron:bridge:begin -->` / `<!-- veron:mcp:begin -->`) inside `~/.gemini/config/GEMINI.md` on the dev server (with `.bak` backup, preserving user rules, and clean removal when disconnecting MCP).

## [0.2.4] - 2026-12-19

### Added
- **Agent PC Control & Managed Browser CDP:** Native Windows screen capture (`image/jpeg` with per-thread DPI awareness and `X-Veron-*` coordinate metadata), monitor/window listing, `SendInput` automation (Unicode typing, scancode hotkeys with hold durations, normalized/capture/screen coordinates), global `RegisterHotKey` kill-switch with stuck-key release, capped JSONL audit log, and isolated Chromium/Edge CDP proxy (`/api/control/*`, `/ws/control/cdp/*`) with automatic browser detection and Firefox-only warning.
- **One-Click Remote MCP Provisioning:** Added Settings -> Agent Control tab with `GET /api/servers/{id}/control/status` and `POST /api/servers/{id}/control/provision` to safely merge `veron-pc` and `veron-browser` (`veron-bridge mcp` / `veron-bridge playwright-mcp`) into `~/.gemini/config/mcp_config.json` over SSH without storing tokens.

## [0.2.3] - 2026-12-18

### Changed
- chore(build): optimize Rust build profiles and automate version bumps on push

### Changed
- **Faster Rust Builds by Default:** Switched `[profile.release]` to parallel codegen without LTO for rapid local rebuilds, added `[profile.dev.package."*"] opt-level = 2`, moved `lto = "thin"` + `codegen-units = 1` to `[profile.dist]` for release installers, narrowed `tokio` features, and enabled Rust's bundled `rust-lld` linker on Windows MSVC via `.cargo/config.toml`.
- **Automatic Versioning & Release on Push:** Added `scripts/bump-version.mjs` and `.github/workflows/auto-release.yml` to automatically bump versions across all tracked manifests, update `CHANGELOG.md`, tag `vX.Y.Z`, and publish GitHub Releases on pushes to `main` (with `[skip release]`, `[minor]`, and `[major]` commit markers); replaced the hardcoded UI version fallback in `GeneralSection.tsx` with build-time `import.meta.env.VITE_APP_VERSION`.

## [0.2.2] - 2026-12-18

### Removed
- Removed the embedded-browser `AGY Hub` launcher and `/api/agy/hub/*` endpoints (remote OAuth sign-in flow cannot complete cleanly over single-port SSH forwarding inside WebView2); AGY CLI live theme sync remains enabled.

## [0.2.1] - 2026-12-18

### Added
- **AGY CLI Live Theme Sync:** Export Veron's active palette (including built-in and custom themes) to `~/.gemini/antigravity-cli/themes/veron.json` locally and per SSH user with debounced auto-sync and one-click sync in Settings -> Appearance (`POST /api/agy/theme/sync`).
- **Per-User Isolated AGY Hub in Built-In Browser:** Launch `agy --hub` directly from a dedicated button in the built-in browser toolbar and empty tab state when an SSH server is configured, using per-UID port selection, `0600` token state files, dedicated SSH `-L` forwarding, one-click stop, and `#t=` token masking in the address bar (`/api/agy/hub/{status,start,stop}`).

### Changed
- Extracted the companion Linux VPS Telegram daemon (`veron-bridge` and `veron-mind`) into its own standalone repository ([T58574/veron-bridge](https://github.com/T58574/veron-bridge)), updating desktop downloads, release packaging, CI, and documentation accordingly.

## [0.2.0] - 2026-12-15

### Added
- **Canonical Data Directory & Automatic Legacy Migration:** State now lives in `%LOCALAPPDATA%\Veron\data\` (or `<exe_dir>\data\` in portable mode via `veron.portable`, overridable with `--data-dir` / `VERON_DATA_DIR`), with automatic idempotent migration from legacy `Veron\.veron` and `Veron\resources\.veron` folders so reinstalls and restarts never lose settings or server lists.
- **Rotating File Logging:** Diagnostic logs write to `<data_dir>/logs/veron.log` (5 MiB x 3 rotation) with an "Open Logs" action in Settings.
- **WebView2 Crash Auto-Recovery & Task Manager Identity:** Automatically detects `ICoreWebView2::ProcessFailed` and rebuilds the UI WebView cleanly without white-screen lockups or killing terminals; adds Windows `winres` metadata and explicit `Veron.Desktop` AppUserModelID.
- **Transparent At-Rest Encryption & Strict ACLs:** Encrypts settings, server configs, workspaces, pinned configs, capture stats, and session snapshots with `AES-256-GCM` (`VRN1`) protected via Windows DPAPI (or `0600` key file on Unix), plus owner-only NTFS DACL / `0700` permissions locally and on remote SSH capture folders.
- **Short-TTL Capture Auto-Cleanup & Infographic Dashboard:** Automatic hour-based screenshot cleanup (default `24h`, selectable `1h`/`6h`/`24h`/`3d`/`7d`/`Off`) both locally and on configured remote SSH servers; rebuilt Settings -> Captures view with KPI cards (sent count, WebP storage saved, auto-cleaned count, active footprint), compression ratio bar, and 7-day activity chart.
- **Seamless In-App Auto-Updater:** Checks GitHub Releases `latest.json` (with Releases API fallback), displays a non-intrusive update banner with live download progress bar, verifies SHA-256 + optional Ed25519 signatures, and applies updates with one-click restart (NSIS `/S /RESTART` and portable `--apply-update`).
- **Detached Daemon & Encrypted Session Restore:** Runs the backend as a detached daemon (`veron.exe --daemon`) so minimizing to tray or restarting the GUI never kills active terminals; adds a Detached GUI Bridge for native browser/tray sync, live OSC 7 / OSC 9;9 CWD tracking, encrypted gzipped scrollback snapshots, and 1-click re-run pills for restored commands across full restarts or OS reboots.
- **Open-Source & AI-Agent Ecosystem Docs:** Added GitHub Actions CI (`.github/workflows/ci.yml`), `latest.json` release manifest generation, `AGENTS.md`, `SECURITY.md`, `CONTRIBUTING.md`, `CHANGELOG.md`, and `docs/API.md`.

### Fixed
- **NSIS Working Directory Bug:** Reset `SetOutPath "$INSTDIR"` in `packaging/windows/veron.nsi` so launching Veron from the installer Finish page no longer creates a split `resources\.veron` directory.
- **Oxlint Cleanliness:** Replaced control-character regex in `BrowserPane.tsx` and resolved React Compiler memoization lint errors.

## [0.1.11] - 2026-04-12

### Added
- Multi-pane ConPTY terminal multiplexer (1-6 panes) with xterm.js 6 + WebGL and git worktree workspaces.
- Embedded native WebView2 browser with per-server profiles, SOCKS5/SSH routing, and WebRTC leak protection.
- SSH/SFTP dual-pane file manager, Ed25519 key management, pinned config editor, and reverse SSH tunnels.
- Mobile LAN remote control via QR code and companion `veron-bridge` Linux VPS Telegram daemon.
- One-shot `POST /api/exec` endpoint for remote agent automation.
