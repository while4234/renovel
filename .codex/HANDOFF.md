# Project Handoff

Last updated: 2026-10-26 16:10 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: batch illustration history cleanup and batch deep-link changes implemented; native acceptance complete; implementation commit b64c81e is ready to push with the handoff documentation commit.

## Current goal

Make image-task batch history behave like ordinary history: terminal batches can be removed through failed-event cleanup, clear-all, and explicit selection; batch rows remain first; ordinary events use execution time ordering; and batch scene rows show project/chapter/scene-category names. Opening a batch from the task center must open the matching project illustration workbench and its exact batch progress dialog.

## Current position

- Domain/contracts accept batch history deletion selections and return deleted/skipped batch IDs.
- Storage uses a tombstone table with compare-and-swap checks, hides deleted batches and linked terminal jobs, preserves generated assets/placements, and keeps deletion idempotent.
- Server global history lists batches before ordinary jobs, removes linked job duplicates, and orders ordinary events by creation time.
- UI cleanup actions include batches, batch rows are always rendered first, and batch progress rows use concrete project/chapter/scene-category labels.
- The batch action now deep-links through the workspace entry point with `batchId`; the workspace loads that exact batch, selects scene illustration, and opens its progress dialog, including completed batches.
- `apps/ui/public/workbench/illustrations.js` was regenerated from the source changes.

## Changed files

- `crates/domain/src/illustrations.rs`, `contracts/illustration.schema.json`, `packages/contracts/src/illustration.ts`
- `crates/storage/src/illustrations.rs`, `crates/storage/src/illustrations/history.rs`, `crates/storage/src/illustrations/history_tests.rs`
- `crates/application/src/illustrations.rs`, `apps/server/src/illustrations.rs`
- `apps/ui/src/illustrations/{background-job-dismissals,background-job-state,background-jobs,batch-generation,client,entry,types,workspace}.ts*`
- `apps/ui/test/background-job-dismissals.test.mjs`

## Validation

- `cargo check --workspace`: passed.
- `cargo test -p renovel-storage --lib illustrations::history_tests`: passed, 13 tests.
- `cargo test -p runtime-core -p renovel-server --lib`: passed, runtime-core 127 and server 91.
- `npm.cmd --prefix apps/ui run typecheck`: passed.
- Targeted illustration UI tests: 63 passed.
- `npm.cmd run test:contracts`: passed, 104 definitions, 42 HTTP operations, 5 bridge commands.
- `npm.cmd run lint:ui`: passed.
- `cargo fmt --all -- --check` and `git diff --check`: passed.
- The full `npm.cmd --prefix apps/ui run test:unit` run had 285 passed, 95 skipped, and 2 existing unrelated model-catalog failures (`imageModelGeneration` is undefined in `invalidateRoleModelCatalog`). The isolated model-catalog test reproduces the same two failures.
- Required serial release commands passed: `npm.cmd run build:desktop:installer`, `npm.cmd run build:android:release`, `npm.cmd run release:check`.

## Native acceptance evidence

- Fresh NSIS install: `D:/workspace/reNovel/.codex/desktop-acceptance-install-20261026c`.
- Installed Windows task center showed both batch rows before ordinary jobs. The selected batch opened the project illustration workbench, scene-illustration tab, and its exact completed progress dialog; rows displayed chapter and scene-category names.
- Desktop progress-dialog matrix screenshots (actual dimensions): `.codex/acceptance-image/20261026/desktop-batch-progress-768x1024.jpg`, `desktop-batch-progress-960x640.jpg`, `desktop-batch-progress-1024x768.jpg`, `desktop-batch-progress-1280x800.jpg`, `desktop-batch-progress-1440x900.jpg`.
- Fresh Android arm64 APK installed/launched on `emulator-5554`. Notification-panel screenshots cover 320x740, 390x844, 402x874, 440x956, and 844x390 landscape; the emulator override is restored to 390x844. Evidence is under `.codex/acceptance-image/20261026/android-image-tasks-*.png`.
- Android profile had no persisted batch rows, so batch-specific mobile progress content was verified on the installed Windows target; Android notification-panel layout was checked across the required matrix. Android functionality remains the user's own device test per project rules.
- Cleanup buttons were not clicked destructively during acceptance; deletion behavior is covered by storage tests and the installed UI showed the batch-aware controls.

## Artifacts

- Windows portable EXE: `target/release/renovel-native.exe`, SHA-256 `C3AD5FC9FD8CB38B6E74535893F965B4B12E60EE90D37E38BA13E93ED4695812`.
- Windows NSIS installer: `target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe`, SHA-256 `80593E6413655E96252B90999B746DB115FABBAFCF64901F4D43760CA730ECCF`.
- Android arm64 APK: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`, SHA-256 `925A1D53C61124A5A296153BDF448AA9E94328691EEC158471B34F2783158033`.

## Risks and next steps

- Existing unrelated model-catalog unit failures remain and should be fixed separately.
- Do not stage generated packages, screenshots, emulator data, or local install directories; they remain ignored.
- Implementation commit: `b64c81e` (`fix: clean up batch illustration history`). Push this commit together with the handoff documentation update.
