# Project Handoff

Last updated: 2026-10-01 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: done

## Current Goal

Deliver PR-15 quality measurement and the separate technical-failure, quality-repair, and user-regeneration paths on the verified PR-14 base. The parent pipeline owns review and the authorized push.

## Current Position

PR-15 implementation, focused tests, contracts, report, and full Rust/UI validation are complete. The scoped local commit is ready for parent verification; no push or merge was performed.

## Recent Actions

- Added `GraphemeNonWhitespaceV1`, target/tolerance bounds, signed net delta, quality statuses, export eligibility, and deterministic deficit/excess allocation.
- Added disjoint retry selectors and error classification that excludes no-scene, policy, stale, cancelled, and duplicate attempts from automatic technical retry.
- Added technical retry, bounded two-round quality repair, and explicit user regeneration service methods/routes; retries rebuild from immutable source chapters.
- Extended publication quality results and Rust/JSON/TypeScript contracts, with a UI preview counting helper.
- Added neutral golden/retry tests and `docs/pr/PR-15-report.md`.

## Changed / Relevant Files

- `crates/application/src/rewrite_quality.rs`: metric, quality evaluation, retry selection, adjustment allocation, and repair-round budget.
- `crates/application/src/rewrite.rs`: quality status assignment, publication quality results, retry paths, fences, and focused tests.
- `apps/server/src/lib.rs`: technical retry, quality retry, and regeneration routes.
- `crates/application/src/lib.rs`: runtime capabilities and public quality exports.
- `crates/contracts/src/lib.rs`, `contracts/runtime.schema.json`, `scripts/generate-contracts.mjs`, `packages/contracts/src/runtime.ts`, `packages/contracts/src/quality.ts`: synchronized quality/retry contracts.
- `docs/pr/PR-15-report.md`, `GIT_NOTES.md`: delivery evidence and maintenance notes.

## Validation

- Rust fmt `--check`, clippy with `-D warnings`, full workspace tests: pass, exit 0.
- `npm.cmd run lint`, `typecheck`, `test:contracts`, `build`, `test:unit`: pass, exit 0.
- Default `npm.cmd run test:e2e`: expected exit 1 because the script targets unavailable `C:\Users\Hi\\.rustup\\toolchains\\stable-x86_64-pc-windows-msvc\\bin\\cargo.exe`.
- Configured E2E with `CARGO=C:\Users\RondleLiu\\.cargo\\bin\\cargo.exe` and `RENOVEL_RUST_TOOLCHAIN=stable-x86_64-pc-windows-msvc`: pass, exit 0.

## Blockers / Risks

- No implementation blocker. The stale default E2E path is an environment limitation and is documented in the PR report.
- Later workbench/export code must reuse `count_graphemes_non_whitespace` and `QualityEvaluation` rather than reimplementing character counts.

## Next Steps

1. Parent pipeline reviews the scoped diff and commit.
2. Parent performs the authorized non-force push after mechanical verification.

## Notes For Next Session

- Do not push from this child. Preserve the source-bound historical revision/current-pointer model.
- Use the installed Cargo override for Rust/E2E commands on this machine.
