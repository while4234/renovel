# Project Handoff

Last updated: 2026-10-18 00:30 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal

Fix automatic rewrite failures for chapters with one approved scene and prevent a chapter that is already published from remaining in, or re-entering, the automatic retry queue.

## Current Position

Implemented in apps/ui/src/workbench-bridge.ts. The deterministic /api/rewrite/plan request now bypasses the provider pool. Automatic publication writes an in-memory terminal fence immediately; published-chapter reconciliation also removes retry markers, pending chapter snapshots, retry priorities, and force flags. Stale chapter snapshots are checked against the terminal fence before and after local planning.

## Recent Actions

- Added regressions for published chapters staying out of the automatic retry lane and for the local planner/provider-pool contract.
- Ran the full Rust workspace and UI suite, contract checks, production UI build, Windows portable/installer builds, and Android arm64 release build.
- Verified the Android APK with apksigner v2 and confirmed the new bridge code is embedded in assets/assets/index-DSbDK9TW.js.
- Launched target/release/renovel-native.exe; the Renovel window stayed responsive.

## Changed / Relevant Files

- apps/ui/src/workbench-bridge.ts: local planning path and automatic publication/retry fences.
- apps/ui/test/workbench-execution.test.mjs: published-retry regression assertions.
- apps/ui/test/workbench.test.mjs: static contract for local planning and stale-queue cleanup.

## Validation

- npm run test:unit -> passed; Rust workspace and 143 UI tests passed.
- npm run test:contracts -> passed.
- npm run build:ui -> passed.
- npm run build:desktop -> passed.
- npm run build:desktop:installer -> passed; MSI and NSIS produced.
- npm run build:android:release -> passed; APK v2 signature verification passed.
- Windows EXE SHA-256: 3B95532D03A68E75D5DD82777061F182616838442F5861BD47CF933610FBA1F0.
- Windows MSI SHA-256: D74D6B0ABDFBC2D7B9388992C7E841ECFBBAFD79906D3D4167F36AA13237218C.
- Windows NSIS SHA-256: 2AC2EA06A2A2B664FE73070F1CFF4B8098B3E6FCAD19C95A1A68D64FBDAF20D7.
- Android arm64 APK SHA-256: FB7C24EC18E68A4F13593A963DAC30217DC4448A36493E76C231AD7272F3E066.

## Blockers / Risks

No Android device is connected (adb devices returned an empty list), so physical Android UI installation was not possible. APK packaging, embedded asset scan, and signature verification passed. Existing Rust dead-code/linker warnings are unrelated.

## Next Steps

1. Review the focused diff.
2. Commit the three changed source/test files plus this handoff and Git notes.
3. Push implementation commit 4ddd5b0 to origin/main.

## Notes For Next Session

- The large untracked .codex runtime-artifact directory is pre-existing and must not be staged.
- Release artifacts are generated under target/release and apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/.
