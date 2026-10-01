# Project Handoff

Last updated: 2026-10-01 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: PR-21 Android implementation and local validation complete; final local commit pending parent review/push

## Current Goal

Deliver PR-21 Android adaptation without widening the shared Rust/UI boundary: safe-area/touch/keyboard behavior, content URI import, SAF export, Keystore credentials, lifecycle/recovery, low-memory signaling, and remote-mode notice.

## Current Position

Android code, bridge plugin, UI paths, capabilities, and docs are complete in the working tree. Desktop remains on its existing filesystem and OS keyring adapters. No push, merge, deployment, or history rewrite was performed.

## Recent Actions

- Split the Tauri entry into shared commands plus desktop and Android hosts. Android uses app-private SQLite/blob storage, a session marker, durable runtime recovery, loopback API, and content-URI rejection at the filesystem boundary.
- Added `renovel-mobile-bridge` with Android SAF import/export, bounded provider streams, Android Keystore AES-GCM credentials, pause/resume/stop/memory lifecycle events, and generated command permissions.
- Added mobile UI document import/export, lifecycle notices, remote-mode wording, safe-area viewport variables, keyboard input sizing, and mobile touch targets.
- Added Android setup/behavior docs and the PR-21 validation report.

## Changed / Relevant Files

- `apps/native/src-tauri/src/lib.rs`, `src/main.rs`, `src/host.rs`, `src/host_android.rs`, `Cargo.toml`
- `apps/native/tauri-plugin-android-bridge/` (Rust plugin, Android Kotlin/Gradle, permission definitions)
- `apps/native/src-tauri/capabilities/mobile.json`, `tauri.conf.json`
- `apps/ui/src/native.ts`, `src/App.tsx`, `src/workbench.tsx`, `src/styles.css`, `index.html`
- `docs/platform/android.md`, `docs/pr/PR-21-report.md`
- `Cargo.lock`, `package.json`, `package-lock.json`

## Validation

- PASS: Rust fmt check, workspace Clippy with `-D warnings`, workspace tests/doc tests, native check, bridge host and `aarch64-linux-android` bridge-only checks.
- PASS: npm lint/typecheck/contracts, production build, UI/unit tests, configured E2E smoke, and `git diff --check`.
- BLOCKED_PLATFORM: Android init/build/device checks. SDK directory has no platform-tools/emulator/cmdline-tools; Android NDK clang is missing, so the full native Android target check and Gradle/Kotlin/device validation remain unverified. Exact evidence is in `docs/pr/PR-21-report.md`.

## Blockers / Risks

- Android verification requires Android SDK command-line tools, platform-tools, emulator or device, NDK clang, and generated `apps/native/src-tauri/gen/android`.
- No secrets, tokens, cookies, credentials, or real novel content were written to the handoff or repository.

## Next Steps

- Run `git diff --check`, remove generated plugin permission output if present, stage only PR-21 files, and create one scoped commit.
- Report the exact commit hash and validation/blocker table to the parent pipeline. Parent owns authorized push; do not push or amend here.
