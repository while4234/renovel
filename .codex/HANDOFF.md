# Project Handoff

Last updated: 2026-10-01 00:00 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: done

## Current Goal

Deliver PR-09's six-step project creation wizard with persisted drafts, immutable source/split/model/template snapshots, atomic idempotent creation, and the split-workspace entry.

## Current Position

Implementation and scoped validation are complete locally. The parent pipeline owns mechanical verification and the authorized push.

## Recent Actions

- Added schema 5 wizard drafts, hidden source staging, and immutable project snapshot persistence with transaction rollback and duplicate-create idempotency.
- Added `ProjectWizardService` validation for automatic mode, concurrency 1–64, target 500–20,000, current source/split CAS, model/template presence, and stale preview rejection.
- Added shared Web routes for draft recovery, source upload, validation, inline model/template management, creation, reopen, and split-workspace entry.
- Replaced the placeholder project modal with the six-step responsive wizard and added parse metadata, confirmation summary, and inline add-model return.
- Added `docs/pr/PR-09-report.md` with command outcomes, migration/rollback notes, and responsive smoke evidence.

## Changed / Relevant Files

- `crates/domain/src/lib.rs`: wizard draft, creation request, and project snapshot contracts.
- `crates/storage/src/lib.rs`: schema 5, draft/staging persistence, snapshot transaction and lookup APIs.
- `crates/application/src/wizard.rs`, `crates/application/src/lib.rs`: shared wizard use case and runtime capability.
- `apps/server/src/lib.rs`, `apps/server/src/main.rs`: storage-backed Web routes and startup storage.
- `apps/ui/src/App.tsx`, `apps/ui/src/styles.css`: six-step wizard and responsive layout.
- `docs/pr/PR-09-report.md`: validation and delivery report.

## Validation

- Rust fmt, workspace tests, npm lint/typecheck/contracts/build/unit, server E2E, and responsive Chrome smoke -> pass.
- Workspace clippy -> not run to completion (exit 1): matching `cargo-clippy.exe` is unavailable in the configured toolchain.

## Blockers / Risks

- No code blocker. Clippy parity requires installing the matching Rust component.

## Next Steps

1. Parent verifies this scoped commit and pushes it.
2. PR-10 consumes `ProjectSnapshot` and starts persistent tasks from the frozen split revision.

## Notes For Next Session

- Use `node scripts/run-cargo.mjs` for Rust commands; the machine's installed cargo path is `C:\Users\RondleLiu\.cargo\bin\cargo.exe`.
- Responsive screenshots are temporary under `.codex/tmp/pr09-responsive/` and are intentionally not committed.
