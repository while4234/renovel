# Project Handoff

Last updated: 2026-10-26 02:04 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: implementation committed; push pending

## Current Goal
交付插图一键生成、角色合并等频率修复、插画工作台提示词模板选择，以及合并输出阅读进度持久化；完成目标项目的桌面与 Android 安装验收。

## Current Position
- 服务端已持久化一键生成批次与批次场景，冻结模板/模型/参考立绘配置，按场景并发执行提示词和生图独立重试，支持取消、恢复、未知任务保护、自动定位插入和 placement_pending。
- 批量场景资格已修复：文生图不要求场景角色确认；图生图只要求至少一个场景角色有主立绘，默认勾选所有可用主立绘角色；已有生成或导入插图、未完成定位的场景锁定。Android 章节/场景勾选已在安装 APK 上实际切换。
- 角色合并候选现在允许出现概率大于等于当前角色；增加服务端和 UI 回归测试。
- 角色、场景、封面单场景生图都支持提示词模板选择，未选择时沿用默认模板。
- 合并输出阅读器通过父 bridge 获取项目 ID，在无正文阶段持续恢复，并把最后阅读章节写入项目隔离的 localStorage；桌面重启后已直接恢复到第 3 章正文。
- 目标项目 `堕落女主成病娇，我只是想回家丫 - 晨光梦`（`e3969e70-8bd6-4b68-90e0-4f4ccfca0d46`）已完成龙一山、梵真诀、慕芊芊三位角色的日漫主立绘；批次 `24058ecd-6045-4c0a-b424-e965462e8d94` 选择第一章和第三章，4 个场景全部成功并自动插入正文。

## Recent Actions
- 完成最终源代码清理，确认 `bridge.js` 无调试符号。
- 串行通过 `npm.cmd run build:desktop:installer`、`npm.cmd run build:android:release`、`npm.cmd run release:check`。
- 安装最新 Windows EXE，打开目标项目合并输出，重启后直接显示第 3 章正文；保存桌面和 Android 原生截图。
- Android 最新 APK 在 320×740、390×844、402×874、440×956、844×390 横屏和 320×280 状态截图；在 390×844 真机窗口点击场景复选框，数量由 10 变为 9。
- 验收回执：`.codex/acceptance-image/20261025/illustration-batch/acceptance-receipt-final.json`。

## Changed / Relevant Files
- `apps/server/src/illustrations.rs`, `apps/server/src/illustration_prompts.rs`, `apps/server/src/illustration_tests.rs`: 批次接口、资格校验、执行器、重试、恢复、自动定位和回归测试。
- `crates/domain/src/illustrations.rs`, `crates/storage/src/illustrations.rs`, `crates/storage/src/illustrations/identity_recovery.rs`: 批次/资产模型和大于等于频率合并规则。
- `apps/ui/src/illustrations/batch-generation.tsx`, `apps/ui/src/illustrations/workspace.tsx`, `apps/ui/src/illustrations/generation-panel.tsx`, `apps/ui/src/illustrations/character-merge.tsx`: 批量弹窗、模板选择、资格和合并 UI。
- `apps/ui/public/workbench/bridge.js`, `apps/ui/src/workbench-bridge.ts`, `apps/ui/test/merge-reader.test.mjs`: 合并输出阅读进度保存/恢复。
- `contracts/illustration.schema.json`, `packages/contracts/src/illustration.ts`: 合同与 DTO。
- `.codex/acceptance-image/20261025/illustration-batch/`: ignored 原生截图和验收回执。

## Validation
- `cargo fmt --all -- --check`: passed.
- `cargo test -p renovel-server --lib illustration_tests -- --nocapture`: 27 passed, 0 failed.
- `npm.cmd run test:contracts`: passed (102 definitions, 42 HTTP operations, 5 bridge commands).
- `npm.cmd --prefix apps/ui run test:unit`: 283 passed, 95 skipped, 0 failed.
- `npm.cmd --prefix apps/ui run typecheck`: passed.
- Release commands passed serially; desktop functional smoke and Android installed layout/checkbox acceptance passed. Android full functional run remains user-owned per project rules.

## Artifacts
- Windows EXE SHA-256: `0A4858BFDC6840DE6514C603815263EAFDFE44F6D332D8B83D93F16A3DDFA5E5`.
- Windows MSI SHA-256: `E28D3BEFFE88CF38F5451DBF8BA9645405F8FC812343763742C2E8E5840B6B33`.
- Windows NSIS SHA-256: `43AD4A5A31DB9DB9F88BF609345961D2AEC75C11F2CB5A9DF6EF4B51C01376DF`.
- Android arm64 APK SHA-256: `9DB6971556A1305A2ACFC596C7B7B6CB5ACA75E3B79ED4252BC402B33B866644`.

## Blockers / Risks
- Existing unrelated Rust dead-code/compiler warnings remain.
- Android native functional acceptance beyond layout and checkbox interaction is intentionally left for the user's own device test.

## Delivery
- Implementation commit `178a358` (`feat: add illustration batches and reader resume`) contains the source, tests, and release documentation recorded above. Push this commit to `origin/main` without force-push.
