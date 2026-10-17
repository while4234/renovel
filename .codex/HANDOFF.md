# Project Handoff

Last updated: 2026-10-17 23:05 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: ready_to_commit

## Current Goal

Make rewrite retry budgets independent per scene within a chapter. Preserve successful scene replacements and the saved word-allocation plan when a chapter fails, so Start or Retry regenerates only failed scenes.

## Current Position

Implemented in `apps/ui/src/workbench-bridge.ts`. Automatic scene generation now gets its own configured retry budget; allocation and publication continue to use the chapter scheduler. A terminal automatic chapter failure records failed window IDs and does not enqueue another whole-chapter retry. `start_rewrite_stage` and `retry_failed` both enter the existing durable resume path, which reuses saved allocation and successful scene results. Explicit `regenerate_rewrite` remains the full reset action.

## Recent Actions

- Added an execution regression covering one successful scene plus two scenes that each fail three times. It verifies 1/4/4 generation counts, independent retry events, one plan/allocation call, and a later retry that calls only the two failed scenes.
- Updated modern and legacy retry-count hints to state that automatic rewrite retries are per scene and other stages are per chapter.
- Made `scripts/patch-legacy-modes.mjs` migrate the old retry hint idempotently; rebuilt checked-in legacy assets and the Vite bundle.
- Built the Windows portable executable, MSI, NSIS installer, and arm64 Android release APK. Launched the final desktop executable and confirmed the real Renovel window opened against the local data directory. No Android device is connected.

## Changed / Relevant Files

- `apps/ui/src/workbench-bridge.ts`
- `apps/ui/test/workbench-execution.test.mjs`
- `apps/ui/src/App.tsx`
- `scripts/patch-legacy-modes.mjs`
- `apps/ui/public/workbench/assets/ProjectEditDialog-HBPVTwhR.js`
- `apps/ui/public/workbench/assets/Wizard-DMWAeO_F.js`

## Validation

- `npm run test:unit`: passed; Rust workspace tests and 142 UI tests passed.
- `npm run test:contracts`: passed.
- `npm run build:ui`: passed; `git diff --check`: passed.
- `npm run build:desktop`: passed.
- `npm run build:desktop:installer`: passed; MSI and NSIS bundles produced.
- `npm run build:android:release`: passed; APK v2 signature verification passed.
- Targeted automatic scene-retry regression: passed with independent 1+3 attempts per failed scene and successful-scene reuse.
- Release artifacts: Windows EXE SHA-256 `15C1E9F5DED6661E887E6964ADF5FD630A7E001940A542864AF63A6AFA910296`; MSI `77EAD630B775FC4852D584884CB6E71CFDCAC811AAEC6561E9E779A9C11C3BE1`; NSIS `49A209496D7AB6F097452EC26DB49798C1884543E007E1BBD1DFC2D81A3B1B3D`; Android arm64 APK `294063730500C0A0978EFF52081B2F23117F7EB277FE4AF2E11D6E98D31CEB20`.

## Blockers / Risks

Physical Android UI installation/acceptance is unavailable because `adb devices` reports no connected device. The APK is built and v2-verified. Existing Rust compiler warnings are unrelated dead-code warnings.

## Next Steps

Update `GIT_NOTES.md`, commit only the intended source/assets/docs, push `main` to `origin`, and report the commit and artifact paths.
