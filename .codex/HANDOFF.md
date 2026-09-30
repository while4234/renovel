# Project Handoff

Last updated: 2026-10-01 04:30 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: completed

## Current Goal

Deliver PR-12 scene review and original-text anchors on the verified PR-11 base. The parent pipeline owns mechanical verification and the authorized push.

## Current Position

Implementation, focused acceptance tests, workspace tests, UI checks, contract checks, build, and configured E2E are complete in the current scoped local commit (`git rev-parse HEAD`). No push, merge, deployment, or history rewrite was performed.

## Recent Actions

- Added source-bound scene candidates with deterministic IDs, paragraph/quote resolution, UTF-8/grapheme-safe highlights, stale hash fencing, and model-coordinate rejection.
- Added approve/reject/category/range adjustment validation, chapter filters and bulk selection, overlap merging, partial-review accumulation, append-only ApprovedSceneSet revisions, and planning fences.
- Added migration 9, source/split/regeneration invalidation, candidate/review/current/history HTTP routes, runtime capability, and Rust/JSON/TypeScript contract parity.
- Added neutral acceptance fixtures for same/cross paragraph, duplicate/missing evidence, emoji/CRLF, stale source/split, adjustments, categories, partial review, regeneration, and reproducibility.

## Changed / Relevant Files

- `crates/application/src/scene_review.rs`, `crates/application/src/summary.rs`, `crates/application/src/lib.rs`
- `crates/domain/src/lib.rs`, `crates/storage/src/lib.rs`
- `apps/server/src/lib.rs`, `apps/ui/src/App.tsx`
- `crates/contracts/src/lib.rs`, `contracts/runtime.schema.json`, `packages/contracts/src/runtime.ts`, `scripts/generate-contracts.mjs`
- `Cargo.toml`, `Cargo.lock`, and the affected crate manifests
- `docs/pr/PR-12-report.md`, `GIT_NOTES.md`

## Validation

- `node scripts/run-cargo.mjs fmt --all -- --check` -> exit 0.
- Workspace Rust tests -> exit 0; all crates passed, including 27 runtime-core tests and 23 storage/9 server tests.
- `npm.cmd run lint`, `npm.cmd run typecheck`, `npm.cmd run test:contracts`, `npm.cmd run build`, and `npm.cmd run test:unit` -> exit 0.
- E2E with `CARGO=C:\Users\RondleLiu\.cargo\bin\cargo.exe` -> exit 0. Default E2E -> exit 1 because the repository script hardcodes unavailable `C:\Users\Hi\.rustup\...\cargo.exe`.
- Workspace clippy -> exit 1 on nine existing `crates/text` warnings and two existing `crates/storage` warnings outside PR-12; no PR-12 warning was reported.

## Blockers / Risks

- Clippy remains red on pre-existing text/storage findings and is outside this PR scope.
- No real provider or network check was used; all fixtures are deterministic and neutral.

## Next Steps

1. Parent performs mechanical verification and the authorized push, then starts the next PR.

## Notes For Next Session

- Use `node scripts/run-cargo.mjs` for Rust commands.
- Set `CARGO=C:\Users\RondleLiu\.cargo\bin\cargo.exe` for this machine's Rust and E2E commands.
