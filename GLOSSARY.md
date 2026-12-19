# GLOSSARY — Veron Domain Vocabulary

Project domain terminology. One term — one meaning; terms from this file are used across code, documentation, and reviews.
Architectural concepts (`module`, `interface`, `depth`, `seam`, `adapter`, `leverage`, `locality`) adhere to standard software design conventions; this document focuses strictly on the project domain.

## Terminals

**Session** — An active PTY session: either a local shell or an SSH session on a remote host. Owns the session history (512 KB ring buffer) and the output stream. The session identifier serves as the pane key.

**Pane** — The visual terminal panel. A pane belongs to a **session**, not to a specific slot in the grid: switching layouts or workspaces repositions the pane rather than recreating it.

**Slot** — A numbered position in the 1–6 grid. A slot maintains the mapping between pane and session, as well as layout proportions.

**Workspace** — A named group of sessions with its own layout and root directory (typically a git worktree). Switching workspaces migrates panes rather than destroying them.

**Terminal Runtime** — The module managing the lifecycle of an individual terminal: xterm instance, WebSocket stream, reconnection, resizing, input, and theming. Exactly one instance per pane; desktop and mobile modes act as its adapters.

**Transport** — The wire layer of the terminal: WebSocket connection, reconnect backoff policy (1000 ms · ×1.5, capped at 8000 ms, 10 attempts), server frame parsing, and the invariant that the initial chunk upon connection replays scrolled history. Socket and environment dependencies are injected, enabling testing without a server or browser.

**Needs Input** — An agent state detected by inspection of the terminal scrollback buffer (`agentDetection.ts`): indicates that an autonomous agent or command is blocked waiting for human input.

## State

**Registry** — A module that owns a single state domain (workspace, session, preferences, server sync). Registries operate independently; synchronization between domains is handled by a dedicated coordinator module.

**Preferences** — The owner of persistent user preferences: theme, audio feedback, browser parameters, capture TTL, daemon/restore behavior, and updater preferences. Values reside in browser `localStorage` and encrypted `<data_dir>/settings.json`; the module determines the authoritative source for each key.

**Server Sync** — The module responsible for reconciling local state with the server configuration (`/api/settings`, `/api/servers`) bidirectionally.

**StateVault** — Transparent at-rest encryption layer (`AES-256-GCM`, `VRN1` format) protecting persistent state files and session snapshots. Wraps the master data key via Windows DPAPI (`VDP1`) on Windows or a `0600` key file (`VRK1`) on Unix, with automatic migration of legacy plaintext JSON files.

**Detached Daemon** — Background backend mode (`veron --daemon`) that owns PTY sessions, HTTP/WebSocket API, tunnels, and periodic maintenance independently of the desktop GUI window. Closing or hiding the window to the system tray never terminates running terminals.

**GUI Bridge** — Internal HTTP NDJSON stream (`/api/gui-bridge/events`) and state sync endpoint (`/api/gui-bridge/state`) allowing a detached daemon to control the attached desktop GUI's native WebView browser, window visibility, and graceful shutdown.

**SessionSnapshot** — Encrypted checkpoint (`session-snapshot.json` plus gzipped encrypted scrollback blobs under `scrollback/`) recording open sessions, workspaces, live OSC 7 / OSC 9;9 working directories, and last active commands for automatic restoration after full quits, updates, or OS reboots.

**UpdaterManager** — Seamless in-app auto-updater checking GitHub Releases `latest.json`, streaming downloads with live progress, verifying SHA-256 and optional Ed25519 signatures, and applying NSIS (`/S /RESTART`) or portable (`--apply-update`) updates.

## Remote

**Server** — A remote host reachable via SSH: handles connection lifecycle, SFTP file operations, task execution, and capture synchronization.

**Tunnel** — An SSH tunnel: either dynamic SOCKS5 (`-D`) for routing browser traffic through a VPS, or reverse (`-R 127.0.0.1:{remote_port}:127.0.0.1:{local_port}`) for forwarding local ports to the server.

**Browser Profile** — An isolated WebView2/Chromium profile per server: maintains isolated cookies, cache, and hardware emulation parameters.

## Files and Artifacts

**Filesystem seam** — The filesystem abstraction boundary with two adapters: `LocalFs` (host disk confined to allowed roots) and `SshFs` (remote host accessed via Python-over-SSH). Validation policies (valid names, protected paths, archive extraction limits) reside centrally in `fs_policy` and are enforced identically across both adapters.

**FsScope** — Access boundary rule governing a path: `Local` (system directories protected, user home directory is the active workspace) or `Remote` (root access governed by user credentials).

**Capture** — A screen capture stored in `<data_dir>/captures/` (and optionally synced to remote SSH hosts under `umask 077`): image file tracked by capture statistics (WebP compression savings, daily counts) and automatically pruned on a short configurable TTL (default: `24h` / 512 MB cap) locally and remotely.

**VeronPaths** — The single owner of Veron's canonical filesystem layout (`%LOCALAPPDATA%\Veron\data\` on Windows, `<exe_dir>\data\` in portable mode with `veron.portable`, or `--data-dir`): manages captures, downloads, logs, updates, scrollback cache, browser profiles, `settings.json`, `workspaces.json`, `servers.json`, `configs.json`, `capture-stats.json`, `session-snapshot.json`, `.master.key`, and `session.token`, plus automatic idempotent migration from legacy `.veron/` locations.

## Boundaries

**Session token** — A bearer authentication secret guarding API endpoints and WebSockets; generated on startup, injected into desktop window memory (`window.__VERON_TOKEN__`), and persisted in `<data_dir>/session.token` with owner-only permissions.

**Local FS confinement** — Security boundary rule: `/api/fs/*` serves only paths located within `$HOME` and configured workspace roots. Remote SSH browsing is not constrained by local confinement.

**Agent Control** — Opt-in PC automation subsystem (`off` / `observe` / `full`) exposing DPI-aware JPEG screen capture, window listing/focus, Win32 `SendInput` automation, a global kill-switch hotkey, and a capped JSONL audit log (`<data_dir>/logs/control_audit.jsonl`).

**Managed Agent Browser** — Dedicated Chromium-family browser instance launched from `<data_dir>/agent-browser/profile` with loopback-only CDP proxied behind Veron authentication and kill-switch abort (`/api/control/cdp/*`, `/ws/control/cdp/*`).
