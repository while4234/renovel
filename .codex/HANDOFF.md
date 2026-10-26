# Project Handoff

Last updated: 2026-10-26 18:58 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
Release one-click scene reservations when users review/abandon the failed image record or delete its batch notification, including stale reservations left by older versions.

## Current Position
- Implementation commit `7984e7a` is pushed to `origin/main`; final acceptance documentation accompanies it.
- Transactional history cleanup, startup reconciliation and stale-worker protection are implemented. Unreviewed unknown results and genuinely running jobs stay reserved. Existing assets/placements are preserved.
- Prior notification ordering/deep-link fixes (`b64c81e`, `cf662f3`) are retained. This task changes Rust state handling, not responsive UI styles.

## Recent Actions
- Reproduced the disabled scene using neutral pending-review fixtures in installed Windows and Android packages.
- On Windows, reviewed/abandoned a generation record and separately deleted a terminal batch notification; each restored scene availability.
- Recreated an old stale reservation and normally restarted the installed Windows app; startup changed it to cancelled and the UI showed 可生成.
- Captured Android native scene-availability states across the project matrix and 320x280; restored 390x844.
- Removed the task-owned neutral project from desktop data; provider calls: zero.
- Preserved final EXE/NSIS/APK and checksum manifest in `artifacts/private/batch-scene-review-7984e7a/`.

## Changed / Relevant Files
- `crates/storage/src/illustrations/batch_history.rs`: reconcile reviewed scene reservations and batch counters.
- `crates/storage/src/illustrations/history.rs`: release reservations atomically with history cleanup/abandonment.
- `crates/storage/src/illustrations.rs`: recheck on new batch creation and reject stale cancelled-scene writes.
- `crates/storage/src/lib.rs`: repair legacy reservations during startup, without changing schema version.
- `apps/server/src/illustrations.rs`: propagate reservation lookup failures and retain normalized worker state.
- `crates/storage/src/illustrations/history_tests.rs`, `apps/server/src/illustration_tests.rs`: cleanup, restart, unique-lock, race and HTTP-option regressions.
- `GIT_NOTES.md`: release evidence and rollback notes.

## Validation
- Post-native storage history tests: 17 passed; server illustration HTTP tests: 29 passed.
- Full runtime-core/server library tests: 127/92 passed.
- Post-native UI batch/dismissal/bridge tests: 19 passed, no skips.
- UI lint/typecheck, contracts (104 definitions/42 HTTP operations/5 bridge commands), rustfmt and diff checks passed.
- Serial desktop installer build, Android arm64 release build and strict release checks passed.
- Clean release check recorded source commit `7984e7a4c6367cb64606adcb3be66af3acd5ab4d` with `sourceWorktreeDirty: false`.
- Native receipt: `.codex/acceptance-image/20261026-batch-review/acceptance-receipt.json`.
- Windows: CSS 1280x800, DPR 1, screenshot 1282x802; actual review/deletion/reopen/restart states verified.
- Android: 320x740, 390x844, 402x874, 440x956, 844x390 and 320x280 native captures, DPR 1, safe-area top/bottom 24px; default restored to 390x844.

## Artifacts
- Preserved package directory: `artifacts/private/batch-scene-review-7984e7a/`.
- Portable EXE SHA-256: `F94867F3F875502F488DD91909F9C62E72AD86F575AD2DCBC68930CC19FE525A`.
- NSIS SHA-256: `562988578436D4BC7E75E54411CFF208934130A4BEA2BD41E4E087C35DD9E877`.
- APK SHA-256: `EBF5B639102E8029E8DE3E9087587B975C56F5570D187DC5317B382D0D5A9F82`.
- Installed Windows EXE SHA-256: `21B665AE55C642D52BA3A45C5D91F55C8B2A022D7D351C1114CF092D1B578E39` (bundle-marker variation).

## Blockers / Risks
- No blocker for this fix. Real provider generation and Android real-device functional acceptance remain user-owned.
- The previously recorded unrelated model-catalog full UI-suite failures are not addressed; only relevant passing suites are claimed.
- Desktop screenshots cover the affected state at 1280x800; no responsive layout source changed. The attempted native mouse resize did not change the viewport and is not counted as another matrix size.

## Next Steps
1. Install the preserved APK on the user's device. Launching it repairs previously reviewed/deleted stale reservations automatically.
2. Keep the receipt and checksum manifest with the preserved packages.

## Notes For Next Session
- Build Windows and Android serially: both rebuild `apps/ui/dist`.
- Native Windows application data is shared across installer locations. Use unique neutral fixtures and clean them afterwards; do not replace user databases.
- Android fixture copies must include matching SQLite WAL/SHM ownership or be checkpointed before copying.
- Keep packages, databases, screenshots and temporary fixture code out of Git.
