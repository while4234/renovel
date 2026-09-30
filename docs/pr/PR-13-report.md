# PR-13 report · Local rewrite planning and budget

Status: completed locally at the current HEAD; parent pipeline owns mechanical base verification and push.

## Delivered

- Added deterministic `RewritePlan` construction in `crates/application/src/rewrite_plan.rs`.
- Merges only overlapping or exactly touching approved scene ranges within the same chapter; separated approved ranges remain separate windows.
- Carries the approved category set, immutable rule snapshots, fixed facts, read-only context, original text, source revision fences, input hashes, and expected original hashes into every window.
- Uses weighted integer allocation with a stable largest-remainder tie break. The sum of window budgets is exactly the requested target and categories do not multiply the target.
- Rejects stale source/split snapshots, unknown or empty/disabled rules, malformed UTF-8 ranges, protected ranges, conflicting categories, and insufficient input/output/token budgets without truncation.
- Produces a valid `skipped` plan with zero delta when no approved executable scenes exist.
- Exposes `POST /api/rewrite/plan` and the `rewrite.plan` runtime capability for both hosts.
- Synchronized Rust DTOs, JSON schema, generated TypeScript contracts, and contract generation checks.

## Focused acceptance evidence

`runtime-core` rewrite planner tests cover exact target allocation, overlap deduplication, unapproved-gap preservation, title/protected range exclusion, deterministic replay, no-scene skip, stale snapshots, token shortage, conflicting categories, and Unicode-safe read-only context.

## Validation

All commands ran from `D:\workspace\reNovel`; Rust commands used the installed MSVC Cargo through `CARGO=C:\Users\RondleLiu\.cargo\bin\cargo.exe` and `RENOVEL_RUST_TOOLCHAIN=stable-x86_64-pc-windows-msvc` where applicable.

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
| `CARGO=C:\Users\RondleLiu\.cargo\bin\cargo.exe npm.cmd run test:e2e` | PASS, exit 0 |
| default `npm.cmd run test:e2e` | EXPECTED ENVIRONMENT FAILURE, exit 1: repository script targets unavailable `C:\Users\Hi\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\cargo.exe`; installed Cargo override passes |

The required clippy gate also exposed inherited warnings in `crates/text`, `crates/storage`, and `crates/application/src/summary.rs`. They were repaired with behavior-preserving lint fixes (derived default, explicit `is_empty`, collapsed conditionals, stable sort key, UTF-16 chunk handling, a retained public API lint allowance, and a type-complexity simplification allowance); no later PR behavior was added.

## Changed files

- `crates/domain/src/lib.rs`
- `crates/application/src/rewrite_plan.rs`
- `crates/application/src/lib.rs`
- `crates/application/src/summary.rs`
- `apps/server/src/lib.rs`
- `crates/contracts/src/lib.rs`
- `contracts/runtime.schema.json`
- `packages/contracts/src/runtime.ts`
- `scripts/generate-contracts.mjs`
- `crates/text/src/lib.rs`
- `crates/text/src/split.rs`
- `crates/storage/src/lib.rs`
- `.codex/HANDOFF.md`
- `GIT_NOTES.md`

## Scope and rollback

No model request or chapter body mutation is performed. A plan is disposable before execution; reverting the PR removes the planner and route while preserving source, split, and approved-scene revisions. No real provider, network, user novel, credential, or high-risk template content was used.

## Commit

Current HEAD (`feat: add deterministic rewrite planning`)
