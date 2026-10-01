# Project Handoff

Last updated: 2026-10-01 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: ready_for_review

## Current Goal

Complete PR-23 fault-injection, performance, security, license, backup/restore,
and acceptance-traceability evidence for Windows Web, Windows desktop, and
Android. Keep macOS/Linux/iOS explicitly deferred under PR-22.

## Current Position

The PR-23 implementation and validation are complete locally. The worktree is
ready for one scoped local commit; the parent pipeline owns mechanical
verification and any authorized push. No runtime thresholds were changed and
no provider credentials or user content were used.

## Recent Actions

- Added `crates/application/tests/pr23_fault_matrix.rs` for the neutral
  ten-chapter split, retry/network fault, delayed/late response fence,
  duplicate publication, backup/restore, blob integrity, and export arithmetic.
- Added `scripts/pr23-regression.mjs` and root `npm run test:pr23` for fixture,
  byte-boundary, secret, Cargo/npm license, dependency-tree, and p95 profile
  checks.
- Removed machine-specific `C:\Users\Hi` Cargo fallbacks from E2E helpers;
  they now honor `CARGO` or the project-local PATH selected by env.ps1.
- Added MIT metadata to the three npm workspace manifests and updated Z01/Z02
  in `docs/audit/REQUIREMENTS_TRACE.md`.
- Recorded separate Windows Web/Desktop/Android observations in
  `docs/pr/PR-23-report.md`; preserved Android symlink/SAF/Keystore limits.

## Changed / Relevant Files

- `crates/application/tests/pr23_fault_matrix.rs`: PR-23 durable fault matrix.
- `scripts/pr23-regression.mjs`, `scripts/e2e.mjs`, `scripts/run-cargo.mjs`:
  reproducible checks and portable Cargo resolution.
- `package.json`, `apps/ui/package.json`, `packages/contracts/package.json`:
  license metadata and `test:pr23` command.
- `docs/pr/PR-23-report.md`, `docs/audit/REQUIREMENTS_TRACE.md`: evidence and
  traceability.
- `GIT_NOTES.md`: update after the scoped commit with its final hash.

## Validation

- `cargo fmt --all -- --check` -> PASS.
- `cargo clippy --workspace --all-targets -- -D warnings` -> PASS.
- `cargo test --workspace --no-fail-fast` -> PASS, including 3 PR-23 tests.
- `npm.cmd run lint`, `typecheck`, `test:contracts`, `build`, `test:unit`,
  `test:e2e`, and `test:pr23` -> PASS.
- `cargo check -p renovel-native --all-targets` -> PASS (Windows desktop
  compile evidence).
- Android emulator install/launch/relaunch and fresh-process trim-memory smoke
  -> PASS; standard Tauri Android symlink build remains BLOCKED_PLATFORM.
- `git diff --check` -> PASS.

## Blockers / Risks

- Android UI SAF/Keystore/neutral-novel flow and real hardware are NOT RUN.
- Standard Tauri Android packaging is BLOCKED_PLATFORM by Windows symlink
  privilege; direct Gradle/APK evidence remains from PR-21.
- Windows installer/signing and public Web/TLS/live-provider smoke are NOT RUN.
- macOS/Linux/iOS are deferred and must not be called supported or passing.

## Next Steps

1. Review intentional files, stage the PR-23 scope, and create one local
   scoped commit without amend or push.
2. Update `GIT_NOTES.md`/handoff as needed for the committed hash, then report
   the exact hash and final clean worktree to the parent pipeline.
3. Parent performs mechanical base verification and authorized delivery;
   PR-24 handles artifacts and final release recovery evidence.

## Notes For Next Session

- Always dot-source `D:\workspace\reNovel\.codex\toolchains\env.ps1` before
  Rust/Android commands. It keeps caches and toolchains under the repository.
- The PR-23 profile is observational; do not turn it into a new threshold.
- No secrets, tokens, cookies, credentials, raw auth paths, or real novel text
  belong in the report, handoff, or Git notes.
