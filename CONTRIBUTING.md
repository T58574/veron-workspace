# Contributing to Veron

Thank you for contributing to Veron. Both human contributors and AI coding agents (see [AGENTS.md](AGENTS.md)) are welcome.

## Prerequisites

| Component | Requirement |
| :--- | :--- |
| **OS (Desktop App)** | Windows 10 / 11 with WebView2 Runtime |
| **OS (`veron-bridge`)** | Linux (tested on Debian 12+ / Ubuntu 22.04+) |
| **Node.js** | `^20.19.0` or `>=22.12.0` |
| **Rust** | Stable toolchain with `rustfmt` and `clippy` |
| **NSIS (optional)** | Required only for building the Windows installer (`packaging/windows/veron.nsi`) |

## Local Development Setup

```bash
# Install frontend dependencies
npm ci

# Start Vite dev server (frontend HMR)
npm run dev

# Run Veron desktop app in debug mode (in a second terminal)
cargo run --manifest-path src-tauri/Cargo.toml
```

To build a full release binary with embedded frontend assets:

```bash
npm run build
cargo build --release --manifest-path src-tauri/Cargo.toml
```

## Verification Checklist

CI enforces all of the following checks on every pull request. Run them locally before pushing:

```bash
# Frontend: test typecheck, Vitest unit tests, oxlint, TypeScript, Vite build, design-token check
npm run verify

# Desktop Rust
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml

# Companion Linux bridge (if modified)
cargo fmt --manifest-path veron-bridge/Cargo.toml --check
cargo clippy --manifest-path veron-bridge/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path veron-bridge/Cargo.toml
```

## Coding Standards

- **Design tokens:** Use semantic theme tokens defined in `src/index.css`. Hardcoded palette classes or undefined custom utility classes will fail `npm run check:tokens`.
- **Localization:** Every new user-facing string must be added to both English (`en`) and Russian (`ru`) dictionaries in `src/i18n/types.ts` and `src/i18n/translations.ts`.
- **Encrypted state:** Persist new configuration or state files via `src-tauri/src/session/storage.rs` (`read_json_encrypted` / `write_json_encrypted`) rather than raw plaintext JSON.
- **Privacy hygiene:** Never include personal usernames, absolute local paths, hostnames, internal IPs, or secrets in code, tests, docs, or commit messages.

## Commit & Pull Request Guidelines

- Use [Conventional Commits](https://www.conventionalcommits.org/): `feat(scope): ...`, `fix(scope): ...`, `docs(scope): ...`, `refactor(scope): ...`, `test(scope): ...`, `chore(scope): ...`.
- Keep commits atomic (one logical change per commit).
- Update `CHANGELOG.md` under `[Unreleased]` for user-visible features and bug fixes, and update `docs/API.md` if you add or modify HTTP/WebSocket endpoints.
