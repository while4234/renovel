# Project Handoff

Last updated: 2026-10-15 14:35 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: ready_for_review

## Current Goal
修复改写事件生命周期与并发事件可读性：场景只有获得真实模型槽位后才显示进行中，排队任务最多展示前 3 条，整章发布成功后清除该章节的字数分配、场景改写和整章改写临时事件；失败章节仍保留事件用于重试。

## Current Position
- 在整章发布成功分支和自动模式刷新检查点清理成功章节的重试标记、排队标记及旧事件行；失败分支继续保留各场景成功/失败状态。
- 模型池在真实槽位获准后才标记场景进行中，并以一个事件循环交接槽位，避免短暂显示超过并发数；事件序列按插入顺序最多保留 3 条排队行。
- 回归测试确认自动模式和半自动模式的成功章节最后进度帧不再包含该章节的 rewrite 事件，失败场景日志仍可用于 `retry_failed`，并发为 3 时进行中与排队显示均不超过 3。
- 当前代码改动尚未提交。

## Recent Actions
- UI typecheck、workbench 46/46、execution 40/40、UI unit 135/135 全部通过。
- 重建 UI、Windows EXE/MSI/NSIS 和 Android arm64 Release APK。
- 最新 EXE 真实验收：进入暂停自动项目“戏处理女仙相伴的这一周目 - 业卿”的 AI 改写页，显示 7/7 完成且没有残留改写事件。
- Android APK 通过 APK Signature Scheme v2 校验。

## Changed / Relevant Files
- `apps/ui/src/workbench-bridge.ts`: 改写槽位准入、成功章节事件清理、排队事件显示上限。
- `apps/ui/test/workbench-execution.test.mjs`: 自动/半自动成功后事件清理、失败重试日志、并发与排队显示上限回归。
- `apps/ui/test/workbench.test.mjs`: 静态生命周期回归。

## Validation
- `npm.cmd --prefix apps/ui run typecheck` -> passed.
- `node --test apps/ui/test/workbench.test.mjs` -> 46/46 passed.
- `node --test apps/ui/test/workbench-execution.test.mjs` -> 40/40 passed.
- `npm.cmd --prefix apps/ui run test:unit` -> 135/135 passed.
- `npm.cmd run build:ui` -> passed; public/dist Progress SHA-256: `D8C6048F6356E7B81B710AEC24CE0EC375F7C8B985BF4088E9F5FBB0E6975BCD`.
- `npm.cmd run build:desktop:installer` -> passed. EXE `2DB78CE5029A2C04034E84992B843FD447C1B0442E22296BDBECAE5DFE0EA2E9`; MSI `9DD21CD904ECE9E9EC4A4A547DCF6EBBB8805E62CBF2E54391493226CE0E26BC`; NSIS `FC960C5F001CC80823CE72FA974C4F671552D8BE3D7A668DD283DBE5FE909D1D`.
- `npm.cmd run build:android:release` -> passed; APK `0304CF2BFB9BD5C18DB18C67995EF8C38F3074A3C1B285EC082D80B40576A0CC`; APK v2 passed; signer digest `9BD96C4A9F3540C540E7049B98F6D49DBE4644EC97F1FFC241F299074B819FB7`.
- `git diff --check` -> passed.
- `npm.cmd run build:ui` -> passed; latest UI JS `index-Do-G04ji.js`.
- `npm.cmd run build:desktop:installer` -> passed. EXE `0B468DC30C6DE6D77D1D07091BFF2D80EDE0DB1F720CE39266ADED300153628F`; MSI `9735AB0BD627E30094280A08C3A108645E373248D9FF723609041DC6750C2EC7`; NSIS `0637ACD4D696BA87DECE511DAA692C564B9C06C0EB5B6796603525AA2C9C213A`.
- `npm.cmd run build:android:release` -> passed; APK `1A601BAD3239E98DE941F3B2E34CCCD23A96F48260C10429900B180AABDE227B`; APK v2 passed; signer digest `9BD96C4A9F3540C540E7049B98F6D49DBE4644EC97F1FFC241F299074B819FB7`.

## Blockers / Risks
- none

## Next Steps
1. Commit source/tests plus handoff/Git notes, then push `main` to `origin`.
2. Keep generated packages in ignored build directories for distribution.

## Notes For Next Session
- Tauri embeds `apps/ui/dist` into desktop and Android packages; rebuild UI before packaging.
- Successful chapter rewrite rows are intentionally transient; failed chapter rows remain visible until retry or explicit regeneration.
