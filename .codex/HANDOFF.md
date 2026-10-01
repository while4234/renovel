# Project Handoff

Last updated: 2026-10-01 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: PR-19 implementation and required validation complete in one scoped commit; parent review/push pending

## Current Goal

Deliver PR-19's secure, deployable Axum Web path with single-user authentication, durable remote pipeline access, SSE reconnect, protected upload/download routes, and SSRF-safe provider destination validation.

## Current Position

All PR-19 code and documentation are in the working tree. Production `main` uses persistent storage and `serve_secure`; the legacy in-process router remains available for existing tests. No push, merge, deployment, or history rewrite was performed.

## Recent Actions

- Added Argon2id single-user credential initialization, persisted hash metadata, HttpOnly sessions, bearer-token support, CSRF tokens, setup-token support, and exact-origin security middleware.
- Added authenticated SSE event replay and immutable export snapshot browser downloads.
- Added administrator-owned HTTPS/host/DNS destination validation with IPv4/IPv6 sensitive-range and redirect checks.
- Added browser auth gate and credentialed/CSRF-aware UI request helpers.
- Added local/reverse-proxy deployment, storage, restart recovery, and rollback instructions.
- Added `.renovel-data/` to the ignore policy.

## Changed / Relevant Files

- `apps/server/src/auth.rs`, `apps/server/src/lib.rs`, `apps/server/src/main.rs`, `apps/server/Cargo.toml`
- `crates/application/src/remote.rs`, `crates/application/src/lib.rs`, `crates/application/Cargo.toml`
- `apps/ui/src/App.tsx`, `apps/ui/src/workbench.tsx`, `apps/ui/src/styles.css`
- `Cargo.toml`, `Cargo.lock`, `.gitignore`
- `docs/deployment/web.md`, `docs/pr/PR-19-report.md`

## Validation

- Installed toolchain: `C:\\Users\\RondleLiu\\.cargo\\bin\\cargo.exe` with `RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-msvc`.
- Rust fmt, workspace Clippy with `-D warnings`, workspace tests, focused server tests, UI lint/typecheck/contract checks, production build, unit suite, configured E2E smoke, and `git diff --check` pass.
- Unconfigured E2E still targets unavailable `C:\\Users\\Hi` Cargo; configured override passes. Unconfigured direct cargo fmt selected an incomplete `1.97.1` toolchain; configured override passes.

## Blockers / Risks

- No public TLS deployment or real provider call was run; only neutral/local checks were used.
- Native Tauri remains the existing thin local scaffold; deeper desktop lifecycle/packaging work is PR-20 and later.

## Next Steps

- Parent pipeline should verify the scoped commit and perform any authorized push; this child must not push.
- Parent pipeline performs mechanical verification and authorized push.
