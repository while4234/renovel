# Project Handoff

Last updated: 2026-09-30 21:00 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: ready_for_review

## Current Goal

Complete PR-07 TXT ingestion and source revisions for the shared Rust Web/Tauri hosts.

## Current Position

Implementation and validation are complete locally. The final scoped local commit is still pending parent mechanical verification; do not push from this child.

## Recent Actions

- Added `crates/text` strict lossless decoding and previews for UTF-8/BOM, GB18030, Big5, and UTF-16.
- Added `SourceIngestionService`, `InputFilePort`, shared Web upload route, and native command boundary.
- Added storage migration 3 with separate working blobs, source-dependent stale invalidation, and cleanup on publication/CAS failures.
- Added neutral fixtures/tests and `docs/pr/PR-07-report.md` with command exit codes and risks.
- Repaired CRLF fenced-template fixture parsing so required workspace tests pass on Windows.

## Changed / Relevant Files

- `crates/text/src/lib.rs`: encoding detection, strict decoding, raw hash, preview, size/malformed handling.
- `crates/application/src/source.rs`: host-neutral input port and ingestion use case.
- `crates/storage/src/lib.rs`: schema 3, raw/working source revisions, dependent invalidation and cleanup.
- `apps/server/src/lib.rs`, `apps/native/src-tauri/src/main.rs`: shared use-case boundaries.
- `docs/pr/PR-07-report.md`: validation, migration, rollback, risks, review, next PR.

## Validation

- Rust fmt/check/workspace tests -> PASS with `RENOVEL_RUST_TOOLCHAIN=stable-x86_64-pc-windows-msvc`.
- `npm.cmd run lint`, `typecheck`, `test:contracts`, `build`, `test:unit` -> PASS after installing missing workspace dependencies and regenerating the LF contract file.
- E2E -> PASS with explicit installed cargo path; default hardcoded `C:\Users\Hi` path is unavailable.
- Clippy -> BLOCKED: cargo-clippy component unavailable.

## Blockers / Risks

- Matching cargo-clippy is not installed.
- Automatic GB18030/Big5 ambiguity is surfaced for user confirmation; explicit selection is lossless.
- Mobile picker, power-loss, and live provider checks are not run.

## Next Steps

1. Stage only PR-07 files and create one scoped local commit on `main`.
2. Parent orchestrator performs mechanical verification and authorized push.
3. PR-08 may consume `working_blob_hash` for chapter splitting, always bound to source revision.

## Notes For Next Session

- Use `node scripts/run-cargo.mjs` with `RENOVEL_RUST_TOOLCHAIN=stable-x86_64-pc-windows-msvc` on this machine.
- The E2E script defaults to a stale `C:\Users\Hi` cargo path; set `CARGO` explicitly for the smoke test.
