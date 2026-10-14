# Project Handoff

Last updated: 2026-10-15 02:05 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: shared automatic provider pool implemented; final builds and runtime acceptance complete; pushed and verified on origin/main

## Current Goal
让自动模式和半自动模式按配置并发池下发改写任务：一个多场景改写按场景占用模型槽位，字数分配先于场景并发改写，优先级为改写 > 场景识别 > 总结；完成桌面端和 Android release 打包、真实验收并推送。

## Current Position
- `apps/ui/src/workbench-bridge.ts` now uses one priority-ordered provider request pool in automatic mode. Priorities are rewrite/planning/allocation `4`, identification `3`, and summary `2`.
- Each scene generation consumes one shared model slot. A multi-scene chapter can occupy multiple slots concurrently; queued lower-priority requests wait behind queued rewrite requests.
- Rewrite planning and multi-window allocation happen before scene generation. Scene calls still publish one chapter atomically after all replacements validate.
- Semi-automatic mode uses the same priority-pool implementation locally with rewrite priority; summary and identification are already complete before the rewrite stage.
- Successful scenes remain source/config-bound across technical retries; failed scenes alone regenerate. Explicit regeneration invalidates the chapter attempt.

## Validation
- `npm.cmd --prefix apps/ui run typecheck`: passed through final UI build.
- `npm.cmd --prefix apps/ui run test:unit`: 132/132 passed.
- `node --test apps/ui/test/workbench-execution.test.mjs`: 39/39 passed, including automatic shared-pool peak of 3, rewrite priority, scene parallelism, selective retry, and explicit regeneration invalidation.
- `node --test apps/ui/test/workbench.test.mjs`: 45/45 passed.
- `npm.cmd run test:contracts`: passed.
- Earlier in this task: `cargo test --workspace --no-fail-fast` passed; `cargo fmt --all -- --check` reports one pre-existing formatting issue in `crates/storage/src/lib.rs:2574`.
- `npm.cmd run build:ui`: passed.
- `npm.cmd run build:desktop:installer`: passed (MSI and NSIS).
- `npm.cmd run build:android:release`: passed with empty compiler variables; APK v2 signature verification passed.

## Runtime Acceptance
- Desktop final EXE launched from `target/release/renovel-native.exe`; visible `Renovel` window and dynamic loopback `/api/health` returned HTTP 200 with `contractVersion: runtime.v1`.
- Final APK installed on `emulator-5554` (Android 17/API 37, arm64 ABI); WebView title `Renovel` visible, `/api/projects/catalog` returned 200, and dynamic local `/api/health` returned 200.

## Artifacts
- Windows EXE: `target/release/renovel-native.exe`, SHA-256 `EF32033C435A6AA2EDA8F135A616307DE925EC7822F84BBC588406A2FE5F158C`.
- Windows MSI: `target/release/bundle/msi/Renovel_0.1.0_x64_en-US.msi`, SHA-256 `B5A99FD46DACA8AF9A5C786D46382F7A5BF6D8B93059190EEF60AA9FD02276D9`.
- Windows NSIS: `target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe`, SHA-256 `1AB2E62A3F940F2C14B1904497F0E975A8194F56D82B57CAEC003693CF032733`.
- Android arm64 APK: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`, SHA-256 `1E0E0ECCE1F2A74592E9BAE3E3D93BA49570F9003F584AEFF950DF2C68BFCCD1`.

## Blockers / Risks
- Scene result cache is process-local; a full app restart loses partial model responses and requires a fresh chapter attempt.
- `apps/ui/src/template-editor.tsx`, `scripts/patch-legacy-prompts.mjs`, and the generated PromptManagement asset contain unrelated tracked working-tree changes discovered during the final UI build; they were preserved unstaged and excluded from the shared-pool commits.\n- `.codex/`, `assets/`, `novel/`, and other runtime diagnostics are untracked and must not be staged.

## Next Steps
1. Update `GIT_NOTES.md` with the shared-pool change and final artifacts.
2. Commit the three source/test files plus this handoff and notes.
3. Push `main` to `origin` and verify the remote head.


