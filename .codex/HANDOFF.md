# Project Handoff

Last updated: 2026-10-01 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: PR-20 implementation and required validation complete in one scoped commit; parent review/push pending

## Current Goal

Deliver PR-20's native desktop file, lifecycle, credential, capability, and platform-validation path without widening the Web/native boundary.

## Current Position

PR-20 code and documentation are complete in the working tree. The Tauri host now owns persistent native storage, loopback API transport, validated directory operations, lifecycle recovery, single-instance locking, OS keyring access, and a minimal capability set. No push, merge, deployment, or history rewrite was performed.

## Recent Actions

- Added Tauri native persistent storage and loopback API startup with narrow Tauri-origin CORS.
- Added process/OS single-instance locking, clean/unclean session markers, durable restart recovery, close confirmation events, and UI task activity wiring.
- Added directory picker, writable-directory validation, safe directory opening, native export destination routing, OS keyring commands, and zeroization after credential writes.
- Reduced Tauri capabilities to event/window defaults and added desktop bundle metadata.
- Added Windows release build, launch/close/reopen/single-instance smoke evidence plus explicit macOS/Linux and installer limitations.

## Changed / Relevant Files

- `apps/native/src-tauri/src/host.rs`, `apps/native/src-tauri/src/main.rs`, `apps/native/src-tauri/Cargo.toml`
- `apps/native/src-tauri/capabilities/default.json`, `apps/native/src-tauri/tauri.conf.json`
- `apps/server/src/lib.rs`
- `apps/ui/src/native.ts`, `apps/ui/src/App.tsx`, `apps/ui/src/workbench.tsx`, `apps/ui/package.json`
- `Cargo.lock`, `package-lock.json`
- `docs/pr/PR-20-report.md`

## Validation

- Installed toolchain: `C:\Users\RondleLiu\.cargo\bin\cargo.exe` with `RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-msvc`.
- Rust fmt, workspace Clippy with `-D warnings`, workspace tests, native/export focused tests, UI lint/typecheck/contract checks, production build, unit suite, configured E2E smoke, native release build, Windows launch/reopen/single-instance smoke, and `git diff --check` pass.
- `cargo tauri --version` is unavailable because the Tauri CLI is not installed. macOS/Linux build/run/keychain and native picker interaction remain unverified and are recorded in `docs/pr/PR-20-report.md`.

## Blockers / Risks

- No external provider call or real novel was used; only neutral/local checks were used.
- Windows evidence is complete to the available native-app depth. macOS/Linux runners and installer tooling remain release blockers; do not represent them as passing.

## Next Steps

- Parent pipeline should verify the scoped commit and perform any authorized push; this child must not push.
- Parent pipeline performs mechanical verification and authorized push.
