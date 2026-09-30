# Project Handoff

Last updated: 2026-09-30 22:05 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: done

## Current Goal

Deliver PR-08 rich chapter splitting and same-engine preview/save on the verified PR-07 base, with lossless nodes, warnings, limits, and append-only split revisions.

## Current Position

Implementation and required local validation are complete in the scoped PR-08 commit; the parent orchestrator performs mechanical verification and authorized push.

## Recent Actions

- Added `crates/text/src/split.rs` with built-in preset scoring, Chinese/English/Roman/full-width numbering, volume hierarchy, matter handling, Rust regex validation, cancellation, limits, and lossless reconstruction.
- Added `SplitService` and shared Web/native boundaries; Web handlers use `spawn_blocking` for large input.
- Added storage migration 4 and append-only `SplitRevision` persistence with source CAS and stale-pointer reset.
- Added 41 neutral golden cases plus 50 MiB and 10k-chapter evidence, route parity, cancellation, stale preview, and storage tests.
- Added `docs/pr/PR-08-report.md` with real commands, exit codes, migration, rollback, and limitations.

## Changed / Relevant Files

- `crates/text/src/split.rs`, `crates/text/src/lib.rs`: splitter engine and public contracts.
- `crates/application/src/split.rs`, `crates/application/src/lib.rs`: shared preview/save use case.
- `crates/storage/src/lib.rs`, `crates/domain/src/lib.rs`: schema 4 and `SplitRevision`.
- `apps/server/src/lib.rs`, `apps/native/src-tauri/src/main.rs`: host routes/commands.
- `docs/pr/PR-08-report.md`: validation and handoff report.

## Validation

- Rust fmt/check, workspace tests, npm lint/typecheck/contracts/build/unit/e2e -> pass (exit 0).
- Clippy -> not run to completion (exit 1): matching `cargo-clippy.exe` component is unavailable.

## Blockers / Risks

- Install `cargo-clippy` for the configured stable MSVC toolchain before final CI parity.
- Directory-like prefixes require confirmation by design; no universal regex grammar is promised.

## Next Steps

1. Parent pipeline verifies the scoped PR-08 commit and pushes it.
2. PR-09 consumes `SplitRevision`.

## Notes For Next Session

- Use `node scripts/run-cargo.mjs` with `RENOVEL_RUST_TOOLCHAIN=stable-x86_64-pc-windows-msvc`.
- E2E requires an explicit installed cargo path via `CARGO` on this machine.
