# Project Handoff

Last updated: 2026-10-01 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: PR-21 Android verification-fix changes are ready for one local commit on top of 9d1639e91b1bbb85a0da1105d17c0524851de60d; PR-22 iOS/macOS work remains explicitly deferred

## Current Goal

Keep the first release scope to Windows Web, Windows desktop, and Android. Preserve the PR-21 shared Rust/UI boundary and do not start iOS/macOS implementation in this release line.

## Current Position

PR-21 Android code, bridge plugin, UI paths, capabilities, docs, and the verification-fix changes are in the working tree on top of the baseline above. Desktop remains on its existing filesystem and OS keyring adapters. PR-22 iOS/macOS adaptation is blocked/deferred by the current product scope, with no iOS source retained in the workspace. No push, merge, deployment, or history rewrite was performed.

## Recent Actions

- PR-21 split the Tauri entry into shared commands plus desktop and Android hosts. Android uses app-private SQLite/blob storage, a session marker, durable runtime recovery, loopback API, and content-URI rejection at the filesystem boundary.
- PR-21 added `renovel-mobile-bridge` with Android SAF import/export, bounded provider streams, Android Keystore AES-GCM credentials, pause/resume/stop/memory lifecycle events, and generated command permissions.
- PR-21 added mobile UI document import/export, lifecycle notices, remote-mode wording, safe-area viewport variables, keyboard input sizing, and mobile touch targets.
- A project-local dependency setup lane prepared Rust stable 1.98.1, Android SDK API 37/build-tools 37, NDK 29, platform-tools, an emulator, and the `renovel-api37` AVD under `D:\workspace\reNovel\.codex\toolchains`; headless emulator boot smoke passed.
- Android revalidation fixed the missing valid PNG icon, moved the mobile entry attribute to the function accepted by the proc macro, added the Android dynamic-library crate types, corrected Kotlin credential string resolution, and added the root `tauri` npm script required by generated Gradle tasks.
- `npx.cmd tauri android init` and full `aarch64-linux-android` native check pass. The standard `npx.cmd tauri android build --debug --target aarch64` reaches Rust output but is BLOCKED_PLATFORM when Windows denies its `jniLibs` symlink; direct Gradle `:app:assembleArm64Debug` (with the verified `.so` copied into `jniLibs`) passes Kotlin/APK packaging. The APK installs and launches on `emulator-5554` without a crash; force-stop/relaunch and trim-memory command smoke pass.
- The attempted PR-22 iOS/macOS implementation was withdrawn when the first-release scope was narrowed; the worktree returned to the pushed PR-21 baseline.

## Changed / Relevant Files

- `apps/native/src-tauri/src/lib.rs`, `src/main.rs`, `src/host.rs`, `src/host_android.rs`, `Cargo.toml`
- `apps/native/tauri-plugin-android-bridge/` (Rust plugin, Android Kotlin/Gradle, permission definitions)
- `apps/native/src-tauri/capabilities/mobile.json`, `tauri.conf.json`
- `apps/ui/src/native.ts`, `src/App.tsx`, `src/workbench.tsx`, `src/styles.css`, `index.html`
- `docs/platform/android.md`, `docs/pr/PR-21-report.md`
- `Cargo.lock`, `package.json`, `package-lock.json`

## Validation

- PASS: PR-21 Rust fmt check, workspace Clippy with `-D warnings`, workspace tests/doc tests, native check, bridge host and `aarch64-linux-android` bridge-only checks.
- PASS: PR-21 npm lint/typecheck/contracts, production build, UI/unit tests, configured E2E smoke, and `git diff --check`.
- PASS: project-local Android toolchain setup, `tauri android init`, full `aarch64-linux-android` native check with NDK clang, direct Gradle/Kotlin arm64 debug packaging, APK install/launch, force-stop/relaunch, and trim-memory device command smoke.
- BLOCKED_PLATFORM: standard Tauri Android build's Windows symlink step (`Creation symbolic link is not allowed for this system`; Developer Mode/`SeCreateSymbolicLinkPrivilege` unavailable).
- NOT RUN: UI-driven SAF picker import/export, neutral novel import/process/save, Keystore credential round-trip, and lifecycle/recovery notices; bridge sources are compiled and APK launch is verified.

## Blockers / Risks

- Standard CLI packaging still requires Windows Developer Mode or `SeCreateSymbolicLinkPrivilege`; direct Gradle packaging evidence is recorded in `docs/pr/PR-21-report.md`.
- UI-driven SAF/Keystore/lifecycle/recovery acceptance remains a follow-up if a scripted emulator interaction path is added.
- iOS/macOS build, signing, simulator, and device work is explicitly deferred until the product scope reopens.
- No secrets, tokens, cookies, credentials, or real novel content were written to the handoff or repository.

## Next Steps

- Commit the scoped verification-fix files once final diff review is complete; parent pipeline owns any push.
- Keep PR-22 marked blocked/deferred until iOS/macOS is explicitly brought back into scope; do not add iOS source during the current release line.
