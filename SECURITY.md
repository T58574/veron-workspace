# Security Policy

## Security Model

Veron runs a local HTTP/WebSocket API with PTY and filesystem capabilities. It is designed to minimize local and network attack surface by default:

1. **Loopback-Only by Default:** The server binds to `127.0.0.1`. Remote LAN clients are blocked at the connection middleware (`lan_guard`) unless LAN sharing is explicitly enabled by the user.
2. **Per-Session Authentication:** Every launch generates a cryptographic bearer token checked in constant time on all `/api/*` and `/ws/*` routes.
3. **Transparent At-Rest Encryption:** Persistent configuration and session files (`settings.json`, `servers.json`, `workspaces.json`, `configs.json`, `capture-stats.json`, `session-snapshot.json`, and compressed terminal scrollback snapshots under `scrollback/`) are encrypted with `AES-256-GCM` (`VRN1`).
   - On Windows, the master data key (`.master.key`) is protected via **Windows DPAPI** (`CryptProtectData`, user-scoped) with zero master-password friction.
   - On Unix, the key file is restricted to `0600` inside a `0700` data directory.
   - Legacy plaintext JSON files are upgraded transparently on read/write.
4. **Strict File Permissions (ACLs):**
   - Locally, Veron applies owner-only NTFS DACLs on Windows (`SetNamedSecurityInfoW`) and `0700`/`0600` modes on Unix for the canonical data directory, key files, token files, and captures.
   - On remote SSH servers, uploaded screenshots and synced tokens (`~/.veron/token`) are written under `umask 077` with explicit `chmod 700` / `chmod 600`.
5. **Automatic Capture TTL Cleanup:** Screenshots uploaded locally or to remote SSH hosts are pruned automatically on a short default TTL (`24h`, configurable from `1h` to `7d`) to limit exposure of sensitive screen content.
6. **Filesystem Confinement:** `/api/fs/*` confines local browsing to `$HOME` and configured workspace roots, rejecting `..` traversal and symlink escapes.
7. **Verified Auto-Updates:** In-app updates always verify the downloaded artifact's **SHA-256** digest against `latest.json` (or `SHA256SUMS.txt`). When built with `VERON_UPDATE_PUBKEY`, **Ed25519** signature verification is strictly enforced before executing any installer or binary replacement.

## Supported Versions

Security fixes are applied to the latest release on the `main` branch.

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report vulnerabilities privately via **GitHub Security Advisories** ("Security" -> "Advisories" -> "Report a vulnerability" in this repository). Include:
- Affected version and OS
- Clear reproduction steps or proof of concept
- Potential impact and suggested mitigation (if known)

We aim to acknowledge reports within 72 hours and publish a fix as soon as possible.
