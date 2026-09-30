# PR-12 report — scene review and original anchors

Status: completed. One scoped local commit is created below; no push, merge, deployment, or history rewrite was performed.

## Implementation

- Added source-bound scene candidates and an explicit review service. Candidate IDs are deterministic, paragraph IDs and quotes are resolved against the current immutable chapter text, and model or stale byte offsets are ignored. Highlights are emitted only for unique, UTF-8 and grapheme-safe ranges.
- Added chapter filtering and bulk selection, evidence highlighting, approve/reject decisions, category/rule validation, and editable category/paragraph/quote anchors. Missing or duplicate evidence stays review-required until the user rejects or supplies a valid anchor adjustment.
- Added append-only `ApprovedSceneSet` revisions. Each set keeps approved ranges, every explicit review decision, original quote anchors, category-rule snapshots, source/split revisions, source hash, and the summary revision IDs used for each chapter. Partial chapter reviews accumulate prior decisions into the next set revision.
- Added overlap/touching-range merging within a chapter while preserving gaps and category IDs. Planning rejects stale source/split bindings or any candidate without an explicit decision. Source replacement, split replacement, and chapter regeneration stale the affected current set.
- Added additive storage migration 9, HTTP candidate/review/current/history routes, shared runtime capability and Rust/JSON/TypeScript contract parity, and the summary workspace review controls. Fixtures use neutral text and no external provider.

## Acceptance evidence

Focused application tests cover same-paragraph and cross-paragraph anchors, duplicate quotes, missing evidence, emoji and CRLF highlights, source and split staleness, explicit anchor adjustment, unknown categories, model-provided coordinate rejection, overlap merging, partial-review accumulation, planning fences, and regeneration invalidation. The storage suite confirms migration/reopen and existing backup/restore behavior. The UI exposes chapter filtering/bulk selection and editable anchor fields; the API remains the enforcement boundary.

No free-form body editing or model-supplied executable coordinates were added.

## Validation commands

| Command | Exit | Result |
| --- | ---: | --- |
| `$env:CARGO='C:\Users\RondleLiu\.cargo\bin\cargo.exe'; node scripts/run-cargo.mjs fmt --all -- --check` | 0 | pass |
| `git diff --check` | 0 | pass; only Git LF/CRLF conversion notices |
| `$env:CARGO='C:\Users\RondleLiu\.cargo\bin\cargo.exe'; node scripts/run-cargo.mjs test --workspace --no-fail-fast` | 0 | pass; all workspace Rust tests, including 27 runtime-core tests |
| `npm.cmd run lint` | 0 | pass |
| `npm.cmd run typecheck` | 0 | pass |
| `npm.cmd run test:contracts` | 0 | pass |
| `npm.cmd run build` | 0 | pass; server and Vite production build |
| `npm.cmd run test:unit` | 0 | pass; workspace Rust tests and 4 UI tests |
| `$env:CARGO='C:\Users\RondleLiu\.cargo\bin\cargo.exe'; npm.cmd run test:e2e` | 0 | pass; configured Cargo path |
| `npm.cmd run test:e2e` | 1 | repository script hardcodes unavailable `C:\Users\Hi\.rustup\...\cargo.exe`; override above passes |
| `$env:CARGO='C:\Users\RondleLiu\.cargo\bin\cargo.exe'; node scripts/run-cargo.mjs clippy --workspace --all-targets -- -D warnings` | 1 | latest run reports nine existing `crates/text` findings (an earlier full pass also reported two existing `crates/storage` findings); no new PR-12 warning |

## Migration, rollback, and residual risk

Migration 9 is additive and creates `approved_scene_sets` plus chapter-to-summary-revision joins. Current sets become stale when their source, split, or reviewed chapter changes; history remains available. Rollback is an explicit append of an older same-source decision set as a new revision, preserving audit history. No production model or network check was used. Full workspace clippy remains red on pre-existing warnings outside this PR.

## Changed files

- `Cargo.toml`, `Cargo.lock`
- `apps/server/src/lib.rs`, `apps/ui/src/App.tsx`
- `contracts/runtime.schema.json`, `packages/contracts/src/runtime.ts`, `scripts/generate-contracts.mjs`
- `crates/domain/src/lib.rs`, `crates/storage/src/lib.rs`, `crates/storage/Cargo.toml`
- `crates/application/src/lib.rs`, `crates/application/src/summary.rs`, `crates/application/src/scene_review.rs`, `crates/application/Cargo.toml`
- `crates/contracts/src/lib.rs`, `crates/contracts/Cargo.toml`
- `.codex/HANDOFF.md`, `GIT_NOTES.md`
