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

**Preferences** — The owner of persistent user preferences: theme, audio feedback, browser parameters, and capture storage paths. Values reside in browser `localStorage` and `.veron/settings.json`; the module determines the authoritative source for each key.

**Server Sync** — The module responsible for reconciling local state with the server configuration (`/api/settings`, `/api/servers`) bidirectionally.

## Remote

**Server** — A remote host reachable via SSH: handles connection lifecycle, SFTP file operations, task execution, and capture synchronization.

**Tunnel** — An SSH tunnel: either dynamic SOCKS5 (`-D`) for routing browser traffic through a VPS, or reverse (`-R 127.0.0.1:{remote_port}:127.0.0.1:{local_port}`) for forwarding local ports to the server.

**Browser Profile** — An isolated WebView2/Chromium profile per server: maintains isolated cookies, cache, and hardware emulation parameters.

## Files and Artifacts

**Filesystem seam** — The filesystem abstraction boundary with two adapters: `LocalFs` (host disk confined to allowed roots) and `SshFs` (remote host accessed via Python-over-SSH). Validation policies (valid names, protected paths, archive extraction limits) reside centrally in `fs_policy` and are enforced identically across both adapters.

**FsScope** — Access boundary rule governing a path: `Local` (system directories protected, user home directory is the active workspace) or `Remote` (root access governed by user credentials).

**Capture** — A screen capture stored in `.veron/captures/`: image file with associated metadata, managed by retention policies (default: 14 days / 512 MB) and synced with remote hosts.

**Task** — A scheduled background task or reminder persisted in `.veron/tasks.json`; triggers `agy` execution on a VPS and reports results to Telegram.

**VeronPaths** — The single owner of the `.veron/` filesystem layout: captures, downloads, browser profiles, `tasks.json`, `settings.json`, `workspaces.json`, `servers.json`, and `session.token`.

## Boundaries

**Session token** — A bearer authentication secret guarding API endpoints and WebSockets; generated on startup, injected into desktop window memory (`window.__VERON_TOKEN__`) or stored in `.veron/session.token` with restricted permissions.

**Local FS confinement** — Security boundary rule: `/api/fs/*` serves only paths located within `$HOME` and configured workspace roots. Remote SSH browsing is not constrained by local confinement.
