# Project Handoff

Last updated: 2026-10-11 22:20 +0800
Project root: D:\workspace\reNovel
Branch: main
Status: implementation and release validation complete; commit and push pending

## Current Goal

修复工作台阶段重启回退，以及自动改写中断后没有“开始改写”入口；重新构建 Windows 桌面端和 Android arm64 release，并提交推送。

## Current Position

工作台阶段现在通过 workbench_checkpoints 持久化，绑定当前 project/source/source revision/split revision。进入合并输出或自动改写阶段会写入检查点，重启 hydration 优先恢复仍匹配当前源版本的阶段；源或拆分版本变化会自动使旧检查点失效。自动模式在总结、识别、改写三个未完成阶段都保留可恢复的开始入口，失败或进程中断后可继续剩余章节。

最终 Android release APK 已安装到 API 37 emulator emulator-5554 并启动成功；UIAutomator 检查到“我的项目 / 模型配置 / 提示词配置 / 同步”主界面。此前的 Android 用户小说自动流程验收记录仍保存在 .codex/android-usernovel-e2e-result.json，覆盖总结、识别、改写和合并阶段。

## Recent Actions

- Added schema migration 19, storage CRUD and sync packaging for source-bound workbench checkpoints, with restart/rollback/stale-version regression coverage.
- Added server GET/PUT checkpoint endpoints and included the checkpoint in project workspace hydration.
- Updated bridge hydration, stage navigation, automatic completion, and legacy bundle Start-button logic; added bridge and static regression tests.
- Updated schema-version expectations in the PR-23/PR-24 release-flow tests.
- Rebuilt UI, Windows desktop, and Android arm64 release artifacts; Android APK signature scheme v2 verification passed.

## Changed / Relevant Files

- crates/domain/src/lib.rs, crates/storage/src/lib.rs, crates/storage/src/workbench.rs, crates/storage/src/sync_package.rs: checkpoint model, migration, persistence, and sync.
- apps/server/src/lib.rs: checkpoint API and workspace read model.
- apps/ui/src/workbench-bridge.ts: checkpoint persistence/restoration and automatic recovery affordance.
- scripts/patch-legacy-progress.mjs, apps/ui/public/workbench/assets/Progress-DLX7DR-T.js: legacy automatic Start-button recovery condition.
- apps/ui/test/workbench-execution.test.mjs, apps/ui/test/workbench.test.mjs: regression coverage.
- GIT_NOTES.md: release and validation record.

## Validation

- cargo fmt --all -- --check passed.
- cargo test --workspace --no-fail-fast passed.
- npm.cmd --prefix apps/ui run typecheck passed.
- npm.cmd --prefix apps/ui run test:unit passed, 103/103.
- npm.cmd run test:contracts passed.
- git diff --check passed.
- npm.cmd run build:ui passed.
- npm.cmd run build:desktop passed after stopping the stale executable lock.
- npm.cmd run build:android:release passed; APK v2 signature verified.
- Windows release: target/release/renovel-native.exe, 24,440,832 bytes, SHA-256 3BCFF5C342BA1ACA529E8F8C00633B5FB7ED954B855DEBED4FB5CA9931BF388E.
- Android arm64 release: apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk, 30,731,830 bytes, SHA-256 1A4206B0AF0A510767A5B4942291FAE15FCCA1CFD4F4092145EBEEBA35EB707B.

## Blockers / Risks

- Existing compiler warnings in unrelated server/native code remain.
- .codex/ diagnostics, generated targets, emulator data, credentials, and novel source files are intentionally unstaged.

## Next Steps

1. Stage only the implementation, tests, generated legacy bundle, GIT_NOTES.md, and this handoff.
2. Commit the changes and run strict release packaging checks.
3. Push main to origin, then verify the tracked worktree and report commit/artifact details.
