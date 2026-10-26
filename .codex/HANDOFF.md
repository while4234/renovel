# Project Handoff

Last updated: 2026-10-26 18:52 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
Make batch and single image-task notifications share one newest-first execution timeline, support batch history deletion, show readable project/chapter/category labels, and open the exact batch progress from the task center.

## Current Position
- Implementation commits: `b64c81e` (batch cleanup and deep-link) and `cf662f3` (unified timeline and pagination). Batch-first ordering was the reported defect, not the desired behavior.
- Terminal batches participate in selected/single deletion, failed-event cleanup, and clear-all. Storage tombstones, terminal-state/CAS checks, and UI stale-response filtering prevent deleted batches from returning. Assets and placements are retained.
- Batch and ordinary events are combined before sorting by execution/creation time descending and paginating. State/type does not give an event priority.
- Batch progress shows the project name, chapter title, scene number/category and Chinese status. The task-center action selects the project scene-illustration tab and opens that exact batch, including completed batches.

## Recent Actions
- Built the final source commit in an isolated managed worktree because another window is editing Rust files in the primary checkout.
- Ran the Windows installer build, then Android arm64 release build, then strict release check. All passed; release manifest records `cf662f3e3d3a4ea16caee32c798bc0c71f661ef5` and `sourceWorktreeDirty: false`.
- Installed the final Windows NSIS package at `.codex/desktop-acceptance-install-20261026e`; installed the final APK on a separate read-only emulator instance.
- Desktop smoke removed only two temporary records (one failed single job and one failed batch); the final installed application restart kept both hidden. Failed/all confirmation lists included batches; those global operations were cancelled to preserve existing user history.
- Rechecked exact-batch navigation and readable progress labels in the final Windows package.
- Android task-center screenshots cover the full five-size matrix and show a newer single job before an older batch; restored 390x844. Fixtures are terminal and make no provider calls.

## Changed / Relevant Files
- `apps/ui/src/illustrations/background-job-state.ts`, `background-jobs.tsx`: unified order, pagination, selection, deletion visibility.
- `apps/ui/src/illustrations/batch-generation.tsx`, `entry.ts`, `workspace.tsx`, `types.ts`: exact-batch navigation and readable labels.
- `apps/ui/src/illustrations/background-job-dismissals.ts`, `client.ts`: batch cleanup requests/events.
- `crates/storage/src/illustrations/history.rs`, `illustrations.rs`: durable batch deletion and tombstones.
- `crates/domain/src/illustrations.rs`, `crates/application/src/illustrations.rs`, `apps/server/src/illustrations.rs`, illustration contracts: batch deletion API.
- `apps/ui/test/background-job-dismissals.test.mjs`, storage history tests: regression coverage.
- `apps/ui/public/workbench/illustrations.js`: regenerated tracked bundle.

## Validation
- UI typecheck/lint and targeted illustration tests: 64 passed, no skips/failures, repeated on isolated final source.
- Contracts: 104 definitions, 42 HTTP operations, 5 bridge commands passed.
- Earlier unchanged Rust implementation checks passed: workspace check; 13 storage history tests; 127 runtime-core and 91 server library tests; rustfmt and diff check.
- Full UI suite baseline: 285 passed, 95 skipped, 2 unrelated existing `model-catalog-refresh` failures (`imageModelGeneration` undefined); isolated model-catalog test reproduced them.
- Required serial native builds and release check: passed; APK v2 signature verified.
- Initial desktop progress layout matrix: `.codex/acceptance-image/20261026/desktop-batch-progress-{768x1024,960x640,1024x768,1280x800,1440x900}.jpg`. Final chronology/restart/progress recheck: `desktop-timeline-restart-1280x800.jpg`, `desktop-final-batch-progress-1280x800.jpg` (physical 1282x802, CSS 1280x800, DPR 1).
- Final Android matrix: `android-timeline-tasks-*.png` and `android-timeline-matrix.json` under the same directory. Physical/CSS dimensions match each requested size, DPR 1, safe-area top/bottom 24px, no horizontal overflow. Scrolled batch controls are captured separately.
- Final binaries preserved under `artifacts/private/image-task-history-cf662f3/`; build logs/screenshots/fixtures remain ignored.
- Portable EXE SHA-256: `BD330FEFB13E3BED91B61E1D83A722DB6CA2984DB97905BBA21FDCB6053BD858`.
- NSIS SHA-256: `810B961DA52A0414888BCA6EADB25F666BD386D829ED1142D30B59842E024296`.
- APK SHA-256: `BC67A4676FED8E101DB3818588FA09BF1417990BD828DF915F60D117C8A3DAB3`.

## Blockers / Risks
- The unrelated model-catalog unit failures remain.
- Android screenshots cover the task center and batch controls. Exact-batch progress with real summarized chapters and Android functional acceptance remain the user's own device check; desktop verified the full flow.
- Primary checkout has concurrent Rust edits from another window, including `crates/storage/src/illustrations/batch_history.rs`; they are excluded from this delivery and must not be reverted or staged with it.

## Next Steps
1. Install the preserved final packages for the user's device acceptance.
2. Address the unrelated model-catalog test failures separately if requested.

## Notes For Next Session
- Build Windows and Android serially because both repopulate `apps/ui/dist`.
- Final artifacts are copied out of the temporary validation worktree before cleanup.
- New Windows checkouts can produce newline-only generated-file differences; compare normalized content before treating them as source changes.
- The validation worktree remains attached: the app archive tool refused it as the task primary checkout. For new project work use `D:/workspace/reNovel` explicitly; the separate emulator was stopped and delivery packages are preserved in the primary checkout.
