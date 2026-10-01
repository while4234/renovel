# Project Handoff

Last updated: 2026-10-01 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: completed locally in one scoped commit; parent review/push pending

## Current Goal

PR-18 adds partial exports that remain useful while only part of a project is complete: full-book original fallback, selected chapters, merged TXT/per-chapter ZIP/partial summaries, immutable export snapshots/manifests, same-scope statistics, browser/native destination boundaries, and safe temporary writes.

## Current Position

Implementation and validation are complete in one scoped commit. The PR-18 report is at `docs/pr/PR-18-report.md`. No push, merge, deployment, or history rewrite was performed.

## Recent Actions

- Added domain export snapshot/chapter/manifest/statistics records and synchronized Rust/JSON/TypeScript contracts.
- Added additive storage migration 12 and append-only export snapshot persistence with source/project/split ownership and CAS checks.
- Added the shared export service: full original fallback, selected range with necessary volume nodes, stale/failed/skipped/short candidate warnings, source-bound summaries, frozen text/hash/statistics, merged TXT, stored ZIP, summary Markdown/JSON, and snapshot re-rendering.
- Added safe native-directory output (temporary create-new file, write/sync/rename, collision fail/increment, cancellation/path validation/error mapping) and browser destination wording that never treats a server path as a client directory.
- Added HTTP preview/create/snapshot routes, native command boundaries, runtime capabilities, and the UI export stage.
- Added focused export tests for 40,000 → 43,000 and 12,000 → 15,000 arithmetic, zero baseline, snapshot immutability/hash validation, preview/file parity, cancellation, path traversal, collisions, and existing-output preservation.

## Changed / Relevant Files

- `crates/domain/src/lib.rs`, `crates/storage/src/lib.rs`: export records, migration 12, snapshot persistence.
- `crates/application/src/export.rs`, `crates/application/src/lib.rs`: export use case, renderers, statistics, writes, tests, runtime wiring.
- `apps/server/src/lib.rs`, `apps/native/src-tauri/src/main.rs`: HTTP/Tauri export boundaries and error mapping.
- `apps/ui/src/workbench.tsx`, `apps/ui/src/styles.css`: export stage and destination/statistic/warning UI.
- `crates/contracts/src/lib.rs`, `contracts/runtime.schema.json`, `scripts/generate-contracts.mjs`, `packages/contracts/src/runtime.ts`: contract parity.
- `docs/pr/PR-18-report.md`: scoped implementation and validation report.

## Validation

- `cargo fmt --all -- --check`, workspace Clippy with `-D warnings`, and `cargo test --workspace --no-fail-fast` pass; runtime-core export tests pass 7/7.
- `npm.cmd run lint`, `npm.cmd run typecheck`, `npm.cmd run test:contracts`, `npm.cmd run build`, and `npm.cmd run test:unit` pass.
- Default `npm.cmd run test:e2e` exits 1 because the repository script points to unavailable `C:\Users\Hi\\.rustup\\toolchains\\stable-x86_64-pc-windows-msvc\\bin\\cargo.exe`; configured E2E with `CARGO=C:\Users\RondleLiu\\.cargo\\bin\\cargo.exe` and `RENOVEL_RUST_TOOLCHAIN=stable-x86_64-pc-windows-msvc` passes.
- `git diff --check` passes.

## Blockers / Risks

- The native Tauri shell still constructs `RuntimeService::new(HostKind::Native)` without persistent storage in the existing scaffold, so native export commands return a configured-storage error until later desktop bootstrapping supplies storage.
- Default E2E depends on the stale repository Cargo path; the installed Cargo override passes.
- No real provider, credentials, paid API, external network generation, or user novel was used.

## Next Steps

- Parent pipeline should review this scoped diff and perform any authorized push.
- Keep PR-19+ behavior out of this branch.

## Notes For Next Session

- Use `RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-msvc` for direct Cargo commands on this machine.
- Keep credentials, tokens, cookies, `.env` values, and raw auth paths out of handoff/report files.
