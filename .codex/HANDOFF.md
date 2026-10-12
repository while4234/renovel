# Project Handoff

Last updated: 2026-10-12
Project root: D:\workspace\reNovel
Branch: main

## Current goal

修复半自动模式在总结、场景识别、改写阶段的失败恢复和阶段边界，保持单章修复隔离、批量重试遵循项目并发配置，完成双端打包验收并推送。

## Current position

代码已完成，当前工作区包含待提交的半自动阶段门控、批量重试和 legacy UI 生成补丁。正确交互为：总结阶段 Start 只跑总结；总结完成停留阶段 2；Continue 只进入阶段 3、只持久化检查点；阶段 3 的 Start 才发起识别模型请求。识别失败后阶段 3 的 Start 可再次重试。

## Changed files

- `apps/ui/src/workbench-bridge.ts`: Continue 导航与 stage-3 Start 解耦；选定章节批量重试使用单次阶段请求；阶段完成和进度状态保持项目并发及运行态。
- `scripts/patch-legacy-progress.mjs`: 传递 Continue 标记，修正识别待处理数、活动章节日志和 stale completion guard。
- `apps/ui/public/workbench/assets/Progress-DLX7DR-T.js`, `pipeline-CB9O-Iho.js`: 重新生成的 Android/legacy bundle 补丁。
- `apps/ui/test/workbench-execution.test.mjs`, `workbench.test.mjs`, `ui-baseline.test.mjs`: 阶段边界、stage-3 Start/retry、批量并发和 legacy guard 回归覆盖。
- `GIT_NOTES.md`: 本次验证和制品记录。

## Validation

- UI tests: 106/106 passed.
- `npm.cmd run typecheck`, `npm.cmd run lint:rust`, `npm.cmd run test:contracts`, full `cargo test --workspace --no-fail-fast`, `npm.cmd run build:ui`: passed.
- Windows release build: passed. `target/release/renovel-native.exe`, 24,446,976 bytes, SHA-256 `D631172169843C7393EAE132F0287B594F52DE5B6037E3A33797E817A627781C`.
- Android arm64 release build and apksigner v2 verification: passed. APK 30,718,934 bytes, SHA-256 `230175C78C52CE59B5E6ACCFAE31140759F04DEBB2F10BBEF53AB7D1E8FD112F`.
- APK installed and launched on `emulator-5554` as `com.while4234.renovel/.MainActivity`; desktop executable stayed alive during the smoke interval and was then closed.

## Risks / next steps

- Only existing unused-function/linker warnings remain.
- The physical Android device was not available; device acceptance used the project emulator and adb installation/launch checks.
- Commit only the explicitly changed tracked files; leave unrelated `.codex/` diagnostics, `assets/`, `novel/`, and other pre-existing untracked files untouched. Commit and push after the final diff check.
