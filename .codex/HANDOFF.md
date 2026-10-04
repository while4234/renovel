# Project Handoff

Last updated: 2026-10-04 16:48 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: Independent summary/rewrite model roles and validated multi-window allocation are implemented and verified; intentional changes are ready to commit.

## Current goal

Let each project configure a summary model (chapter summary, scene identification, and multi-scene budget planning) independently from a rewrite model (final replacement正文), while preserving old projects, immutable snapshots, existing prompt/template contracts, and user-controlled quality retries.

## Implemented

- Added optional `summaryModelId` and `rewriteModelId` to wizard drafts. Legacy `modelId` remains the rewrite alias and fallback for old clients.
- Project creation and settings canonicalization freeze role-specific model revisions/configs in existing `configJson`; no database schema or template record changes were introduced.
- Summary processing/regeneration and scene-planning allocation resolve the summary role. Final rewrite generation resolves the rewrite role. Missing role config falls back to that role's catalog record, never to the other role's endpoint.
- Multi-window rewrite flow performs one validated allocation request only when there are multiple windows, then one grouped replacement request per accepted group. Single-window chapters skip allocation. Publication continues using the original source-bound plan and `replacements[]`.
- Allocation validation enforces full window coverage, positive exact total budget, and only overlapping/directly adjacent same-chapter grouping. No automatic word-count retry or adult-specific backend rule was added.
- UI wizard and project settings expose separate role selectors; old settings transparently show the same model for both roles until changed.

## Relevant files

- `crates/domain/src/lib.rs`
- `crates/application/src/wizard.rs`
- `crates/application/src/settings.rs`
- `crates/storage/src/lib.rs`
- `apps/server/src/lib.rs`
- `apps/ui/src/App.tsx`
- `apps/ui/src/workbench-bridge.ts`
- `apps/ui/src/workbench.tsx`
- `apps/ui/test/workbench.test.mjs`

The pre-existing untracked `docs/rebuild-plan/rewrite-quality-prompt-experiment.md` is unrelated and must remain unstaged.

## Validation completed

- `cargo check --workspace` passed after the latest role-fallback changes.
- `cargo test -p runtime-core --no-fail-fast` passed (74 unit/integration tests plus release-flow tests).
- `cargo test -p renovel-storage --no-fail-fast` passed (36 tests).
- `cargo test -p renovel-server --no-fail-fast` passed (22 library tests and 3 binary tests).
- `cargo test --workspace --no-fail-fast` passed (all workspace unit, integration, and doc tests).
- `npm.cmd --prefix apps/ui run typecheck` passed.
- `npm.cmd --prefix apps/ui run test:unit` passed (29 tests).
- `npm.cmd run test:contracts`, `npm.cmd run build`, and `npm.cmd run lint:ui` passed.
- `npm.cmd run build:desktop` passed after the final robustness guard; current artifact is `target/release/renovel-native.exe` (SHA-256 `3E52D4EF16C85A472DE4700ACB7C7FBF275E2EB477E956A9A789E14B72BC04D9`).
- Focused tests prove distinct frozen model endpoints/protocols and wizard role IDs; prompt tests prove template ordering and adult-neutral built-in allocation text.

## Remaining steps

1. Keep the pre-existing experiment document unstaged; the intentional source changes are committed as `09e7b2d`.
2. If packaging is requested, build desktop/Android separately and report any host toolchain blockers; do not claim a stale artifact is current-source verified.

Never place credentials, `.env` values, raw prompts, or generated chapter text in this file.
