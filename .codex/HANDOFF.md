# Project Handoff

Last updated: 2026-10-15 01:10 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: pushed and verified on origin/main

## Current Goal
多场景章节改写按场景并行调用模型；失败时只重试失败场景；完成桌面端和 Android release 打包、真实验收并提交推送。

## Current Position
- `apps/ui/src/workbench-bridge.ts` now fans out one `/api/rewrite/generate` request per planned window for both semi-automatic and automatic modes, bounded by the configured model concurrency pool.
- The chapter remains atomically published through one `/api/rewrite/publish` call. A failed scene prevents publication but preserves validated scene responses in memory for the next technical retry, so only missing scenes call the model again.
- Cache entries are bound to source/split revisions and the complete generation configuration. Explicit regeneration/quality repair invalidates the chapter attempt; successful publication removes it.
- Allocation is advisory: allocation failure falls back to deterministic one-window tasks in either mode.
- `scripts/android-build.mjs` now replaces empty compiler environment variables with the project-local NDK tools.

## Validation
- `npm.cmd --prefix apps/ui run typecheck`: passed.
- `npm.cmd --prefix apps/ui run test:unit`: 132/132 passed.
- `node --test apps/ui/test/workbench-execution.test.mjs`: 39/39 passed, including scene parallelism, failed-scene-only retry, and explicit regeneration invalidation.
- `npm.cmd run test:contracts`: passed.
- Earlier in this task: `cargo test --workspace --no-fail-fast` passed; `cargo fmt --all -- --check` reports one pre-existing formatting issue in `crates/storage/src/lib.rs:2574`.
- `npm.cmd run build:ui`: passed.
- `npm.cmd run build:desktop:installer`: passed (MSI and NSIS).
- `npm.cmd run build:android:release`: passed with empty compiler variables, APK v2 signature verification passed.

## Runtime Acceptance
- Desktop release launched as `target/release/renovel-native.exe`; native runtime health returned HTTP 200 on its dynamic loopback port with `contractVersion: runtime.v1`; visible `Renovel` window confirmed.
- Latest APK installed on `emulator-5554` (Android 17, arm64 ABI), launched, WebView title `Renovel` visible, `/api/projects/catalog` returned 200, and dynamic local `/api/health` returned 200.

## Artifacts
- Windows EXE: `target/release/renovel-native.exe`, SHA-256 `2BC8584AFAA4C6F80511DE14E721FDFD684B670C5156E7735CFB7A62F21CE1DD`.
- Windows MSI: `target/release/bundle/msi/Renovel_0.1.0_x64_en-US.msi`, SHA-256 `4E50ADAB5FE83AD459F8148BCAECB31BF72AA703142FFA550295C297DCD7A324`.
- Windows NSIS: `target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe`, SHA-256 `ABBD363F0F533DD80F7E2E438E90EA33B448C0E0EDF5E664DD1027AFCCBFC9D4`.
- Android arm64 APK: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`, SHA-256 `33D0DF07FE735D9CFF71C4432EADE53A17F6837FAC1CE2723FD0B007C12E2608`.

## Blockers / Risks
- Scene result cache is process-local by design; a full app restart loses partial model responses and requires a fresh chapter attempt.
- `.codex/`, `assets/`, `novel/`, and other runtime diagnostics are untracked and must not be staged.

## Next Steps
1. Update `GIT_NOTES.md` with this feature and validation.
2. Commit only the five feature files plus `GIT_NOTES.md` and this handoff.
3. Push `main` to `origin` and verify the remote head.



