# PR-11 report — traceable chapter summaries and source evidence

Status: completed. One scoped local commit is present; no push, merge, deployment, or history rewrite was performed.

## Implementation

- Added additive schema migration 8 for summary runs, independent chapter summary/identification tasks, append-only revisions, and per-stage attempts. A run captures source revision, full source hash, immutable snapshot JSON/hash, idempotency key, stop state, and revision. Each chapter task stores its ordered chapter ID, source hash, snapshot hash, current revision pointer, separate summary and identification statuses, and error classification.
- Added the shared summary service and neutral deterministic model boundary. Summary and source-scene identification are separate model calls; model responses are limited to the `characters`, `keyEvents`, `plot`, and scene-evidence schemas. No reasoning field is read or persisted.
- Added UTF-8-safe long-chapter chunking with overlap, ordered deduplicating merge, context-budget planning warnings, one schema/format repair per chunk, and failed-subtask-only retry. Identification uses paragraph IDs and quotes from the immutable chapter text to calculate byte ranges; unknown or ambiguous evidence is retained with `reviewRequired` instead of guessed coordinates.
- Added explicit classification for empty, malformed JSON, schema-invalid, truncated, refused, context-budget, provider, and evidence-review outcomes. Single-chapter regeneration appends a new revision and keeps the old current pointer when the new attempt fails.
- Added HTTP start/list/check/process/stop/continue, ordered chapter inspection, current revision, historical revision, and single-chapter regeneration routes. The project workspace UI exposes start, stop/continue, status checks, context warnings, ordered chapter state, source/snapshot hashes, and summary/evidence inspection.
- Updated Rust/JSON-schema/generated TypeScript contracts and runtime capabilities. Fixtures remain neutral and provider-free.

## Acceptance evidence

Focused application tests cover:

- normal two-chapter processing, empty `characters`, long chapter chunk coverage with overlap and no gaps, and ordered display after out-of-order chapter completion;
- malformed JSON repaired once, empty/truncated/refused response classification, and context-budget warnings before processing;
- successful summary followed by identification refusal and an identification-only retry with no second summary call;
- UTF-8 byte evidence ranges, unknown paragraph/quote review flags, source/snapshot hashes, append-only history, and failed regeneration retaining the previous current revision.

The server integration test starts and processes a neutral project, checks ordered chapters, reads history, and reads the current revision through HTTP. No real provider/API call or user novel was used.

## Validation commands

| Command | Exit | Result |
| --- | ---: | --- |
| `node scripts/run-cargo.mjs fmt --all -- --check` | 0 | pass |
| `git diff --check` | 0 | pass; only Git LF/CRLF conversion warnings |
| `$env:CARGO='C:\Users\RondleLiu\.cargo\bin\cargo.exe'; node scripts/run-cargo.mjs test -p renovel-storage -p runtime-core -p renovel-server --no-fail-fast` | 0 | pass; 23 storage, 19 application, 9 server tests |
| `$env:CARGO='C:\Users\RondleLiu\.cargo\bin\cargo.exe'; npm.cmd run test:unit` | 0 | pass; workspace Rust tests and 4 UI tests |
| `npm.cmd run lint` | 0 | pass |
| `npm.cmd run typecheck` | 0 | pass |
| `npm.cmd run test:contracts` | 0 | pass |
| `$env:CARGO='C:\Users\RondleLiu\.cargo\bin\cargo.exe'; npm.cmd run build` | 0 | pass; server and Vite production build |
| `$env:CARGO='C:\Users\RondleLiu\.cargo\bin\cargo.exe'; npm.cmd run test:e2e` | 0 | pass; Web health smoke |
| `$env:CARGO='C:\Users\RondleLiu\.cargo\bin\cargo.exe'; node scripts/run-cargo.mjs clippy --workspace --all-targets -- -D warnings` | 1 | blocked by 9 existing `crates/text` warnings plus existing `crates/storage` warnings in PR-10's `append_split_revision`/pipeline-limit code; no new summary warning remains |
| `npm.cmd run test:e2e` (without `CARGO`) | 1 | repository script uses unavailable `C:\Users\Hi\.rustup\...\cargo.exe`; configured Cargo override passes |

## Migration, rollback, and residual risk

Migration 8 is additive. Existing source, split, and pipeline rows remain unchanged. A failed summary revision never replaces the task's previous current pointer; historical rows remain available for inspection. To roll back behavior, stop summary processing and leave the prior current revision selected while retaining migration data.

The summary model boundary is synchronous and provider-neutral. The HTTP process endpoint runs queued chapters in order; callers can process individual chapters out of order through the application service and regenerate one chapter. A future provider/worker adapter can implement `SummaryModel` without changing storage or UI contracts. Full workspace clippy remains red only on pre-existing lint findings outside this PR's summary code.

## Changed files

- `.codex/HANDOFF.md`
- `GIT_NOTES.md`
- `apps/server/src/lib.rs`
- `apps/ui/src/App.tsx`
- `apps/ui/src/styles.css`
- `contracts/runtime.schema.json`
- `crates/application/src/lib.rs`
- `crates/application/src/summary.rs`
- `crates/contracts/src/lib.rs`
- `crates/domain/src/lib.rs`
- `crates/storage/src/lib.rs`
- `docs/pr/PR-11-report.md`
- `packages/contracts/src/runtime.ts`
- `scripts/generate-contracts.mjs`
