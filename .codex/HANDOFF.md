# Project Handoff

Last updated: 2026-10-01 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: completed locally

## Current Goal

PR-17 adds project-independent Basic/AI/strategy settings with immutable project copies, pre-save impact previews, field-level derived invalidation, shared native/HTTP operation locks, source replacement/re-split confirmation, and credential/config protections.

## Current Position

Implementation is complete and committed locally in the PR-17 scoped commit. PR-16 remains the verified baseline. No push, merge, deploy, or history rewrite was performed.

## Recent Actions

- Added migration 11 for project settings/revisions, one project operation lock, derived invalidations, and reference-only global config.
- Added SettingsService preview/save/revision/invalidation/global-config APIs with CAS and a dependency matrix; target-only changes invalidate quality and stale current rewrite output from default reads/export paths.
- Applied lock guards to pipeline, summary processing/regeneration, rewrite publication, source/split/project-name/settings/global-config mutations, with lock reasons and affected chapter counts returned through HTTP and shared by native commands.
- Added source replacement and re-split confirmation copy in the wizard and a project settings panel with JSON group editors, debounced impact preview, lock state, and save controls.
- Added Rust, HTTP, UI, contract, and storage tests for project isolation, CAS races, lock conflicts, matrix coverage, stale output exclusion, and credential rejection.

## Changed / Relevant Files

- crates/domain/src/lib.rs, crates/storage/src/lib.rs: settings, revisions, locks, invalidations, global config, migration 11, stale-output filtering.
- crates/application/src/settings.rs, crates/application/src/lib.rs: settings service, impact matrix, host capability wiring.
- crates/application/src/summary.rs, crates/application/src/rewrite.rs: operation-lock guards and lifecycle release.
- apps/server/src/lib.rs, apps/native/src-tauri/src/main.rs: HTTP routes/error mapping and Tauri commands.
- apps/ui/src/App.tsx, apps/ui/src/styles.css: settings UI and replacement/re-split confirmations.
- contracts/runtime.schema.json, scripts/generate-contracts.mjs, packages/contracts/src/runtime.ts: synchronized settings/global-config DTOs.
- docs/pr/PR-17-report.md: scoped delivery and validation report.

## Validation

- cargo fmt --all -- --check, cargo clippy --workspace --all-targets -- -D warnings, and cargo test --workspace --no-fail-fast pass with the installed stable MSVC toolchain.
- npm.cmd run lint, npm.cmd run typecheck, npm.cmd run test:contracts, npm.cmd run build, and npm.cmd run test:unit pass.
- Default npm.cmd run test:e2e exits 1 because the repository script points to unavailable C:\Users\Hi\\.rustup\\toolchains\\stable-x86_64-pc-windows-msvc\\bin\\cargo.exe; configured E2E with CARGO=C:\Users\RondleLiu\\.cargo\\bin\\cargo.exe and RENOVEL_RUST_TOOLCHAIN=stable-x86_64-pc-windows-msvc passes.

## Blockers / Risks

- The native Tauri shell still constructs its runtime without persistent storage in main; its new commands are wired to the shared service boundary and return a configured-storage error in the existing scaffold until native storage bootstrapping is addressed by the later desktop work.
- No real provider, credential, paid API, external network generation, or user novel was used.

## Next Steps

- Parent pipeline should review the scoped diff and perform any authorized push.
- PR-18 export remains out of scope; stale current rewrite pointers are excluded by storage read paths and retained in append-only history.

## Notes For Next Session

- Use RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-msvc for direct Cargo commands on this machine.
- Keep credentials, tokens, cookies, .env values, and raw auth paths out of handoff/report files.
