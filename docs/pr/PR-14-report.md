# PR-14 report · bounded rewrite patches and atomic publication

Status: completed locally. The parent pipeline owns mechanical verification and the authorized push.

## Delivered

- Added a strict `ModelWindowReplacements` JSON contract. The model can return only a non-empty list of `{windowId, replacement}` objects; unknown fields, duplicate or unknown windows, partial/truncated JSON, refusals, invalid control characters, oversized responses, and whitespace-only replacements are rejected.
- Built source-bound `PatchSet` records from the PR-13 plan. Coordinates, chapter IDs, original text, and expected hashes are copied from the plan; model output cannot add a range or perform a global replacement.
- Added reverse and streaming UTF-8 byte-range application. Both paths reject duplicate IDs, overlaps, invalid boundaries, stale original text or hashes, protected ranges, and out-of-bounds edits. Empty patch application is identity and all untouched bytes are retained.
- Added basic structural candidate checks and deterministic result hashes. Candidates are assembled from the immutable split chapter snapshot, so a prior expanded result cannot become the next input.
- Added additive storage migration 10 for append-only chapter candidates, current pointers, and source-bound window response cache. Candidate result blobs are published before the transaction and cleaned when validation/transaction publication fails.
- Added atomic per-chapter current-pointer publication, duplicate publication fencing, late/cancelled/generation/response-ID fences, explicit restore of a historical candidate, and Web publish/cancel routes using the shared application service.
- Synchronized Rust DTOs, JSON schema, generated TypeScript contracts, and contract generation checks.

## Focused acceptance evidence

`runtime-core` rewrite tests cover:

- empty identity and Unicode/combining-character outside-window preservation;
- randomized reverse/streaming application equivalence and untouched suffix/prefix bytes;
- unknown, duplicate, missing, overlapping, out-of-bounds, stale-text, stale-hash, protected-range, refusal, and malformed-response rejection;
- one invalid window producing no chapter candidate or cache row;
- duplicate response and response-ID fencing, late generation rejection, cancellation, rerun deduplication, and restoration of the previous valid candidate;
- immutable source/split snapshot checks before cache or candidate publication.

Storage tests cover migration/reopen, append-only current/history pointers, failed publication rollback with the old pointer retained, duplicate publication, historical restoration, source binding, window-cache deduplication, and blob cleanup.

## Validation

All commands ran from `D:\workspace\reNovel`. Rust commands and the configured E2E use the installed MSVC Cargo through `CARGO=C:\Users\RondleLiu\.cargo\bin\cargo.exe` and `RENOVEL_RUST_TOOLCHAIN=stable-x86_64-pc-windows-msvc`.

| Command | Result |
|---|---|
| `node scripts/run-cargo.mjs fmt --all -- --check` | PASS, exit 0 |
| `node scripts/run-cargo.mjs clippy --workspace --all-targets -- -D warnings` | PASS, exit 0 |
| `node scripts/run-cargo.mjs test --workspace --no-fail-fast` | PASS, exit 0 |
| `npm.cmd run lint` | PASS, exit 0 |
| `npm.cmd run typecheck` | PASS, exit 0 |
| `npm.cmd run test:contracts` | PASS, exit 0 |
| `npm.cmd run build` | PASS, exit 0 |
| `npm.cmd run test:unit` | PASS, exit 0 |
| configured `CARGO=... npm.cmd run test:e2e` | PASS, exit 0 |
| default `npm.cmd run test:e2e` | EXPECTED ENVIRONMENT FAILURE, actual exit 1: `scripts/e2e.mjs` targets unavailable `C:\Users\Hi\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\cargo.exe`; the installed Cargo override passes |
| `git diff --check` | PASS |

## Changed files

- `crates/application/src/rewrite.rs`
- `crates/application/src/lib.rs`
- `crates/domain/src/lib.rs`
- `crates/storage/src/lib.rs`
- `apps/server/src/lib.rs`
- `crates/contracts/src/lib.rs`
- `contracts/runtime.schema.json`
- `packages/contracts/src/runtime.ts`
- `scripts/generate-contracts.mjs`
- `.codex/HANDOFF.md`
- `GIT_NOTES.md`

## Scope, migration, rollback, and risks

No model/network call, original source mutation, global text replacement, PR-15 quality retry, user novel, credential, or external write was used. Migration 10 is additive. To roll back a candidate, move the chapter current pointer to a retained historical `RewriteRevision`; source and split revisions remain untouched. Failed blob publication or transaction validation removes unreferenced temporary blobs. The durable scheduler lease/fence integration remains owned by the existing pipeline service; this PR's response fence is scoped to the shared rewrite service and source/split revision checks.

## Commit

The single scoped local commit has been created; the parent pipeline receives its full hash for review and any authorized push. No push or merge was performed.
