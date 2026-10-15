# Project Handoff

Last updated: 2026-10-15 15:02 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: ready_for_review

## Current Goal
修复自动模式改写事件的真实生命周期：场景改写只有取得模型并发槽位后显示“进行中”，排队任务继续显示“排队中”，并保持并发池与事件状态一致。

## Current Position
- 已修复场景改写在模型池准入前提前发布 `pipeline-scene-status: running` 的问题；现在只在共享模型池准入回调中写入运行状态。
- 自动模式的总结/识别活动行补齐 `status: running`，共享槽位占用可被事件面板准确呈现。
- 已补充自动模式三路共享并发池回归断言，确认 3 个占用槽位都显示为进行中。

## Changed / Relevant Files
- `apps/ui/src/workbench-bridge.ts`
- `apps/ui/test/workbench-execution.test.mjs`

## Validation
- `npm --prefix apps/ui run typecheck` passed.
- `npm --prefix apps/ui run test:unit` passed: 135/135.
- `npm run build:ui` passed.
- `npm run build:android:release` passed; APK v2 verified. APK SHA-256: `50D8137487C909FFADAC193741635C96AA24122B49C2977E6CC257AC1FC35CFA`.
- `npm run build:desktop:installer` passed after stopping the previously running desktop binary. EXE SHA-256: `832189A4B7D7D0CCE278B52E9EC3FBC26A43E88C9018E7CBAD79A67F36441D7D`; MSI: `D2C0B2695DCEB9EB8FACA88D2A38E5C055586153B5DB93BCACF50C8E90E2F3D2`; NSIS: `9A904F319CEBA5D410C07C7B2941E14051BCDADF54EA08B349F4399144CFE3F1`.
- Android output: `D:/workspace/reNovel/apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`.

## Blockers / Risks
- No code blockers. Desktop build initially hit a file lock because an old `renovel-native.exe` was running; the process was stopped and the build completed.
- Existing untracked `.codex` diagnostics and user files were left untouched and are not part of the change.

## Next Steps
1. Commit only the two source/test files and this handoff/Git notes.
2. Push `main` to `origin`.
3. Deliver the new APK and desktop installer paths plus hashes for reinstall verification.
