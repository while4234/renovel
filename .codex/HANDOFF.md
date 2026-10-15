# Project Handoff

Last updated: 2026-10-15 08:01 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
让自动模式与半自动模式一样支持单章 AI 改写，并把章节内的字数分配、每个场景改写及结果状态分别展示。失败章节重试时复用成功场景，只重新生成失败场景；改写完成后当前选中的章节立即显示正文。

## Current Position
- 已修复场景事件标签：`场景改写1/2/3` 保留成功、进行中、失败或复用状态，不再展示内部 `window-*` ID。
- 已修复完成事件后的详情刷新：当前选中章节在改写完成后会重新读取完整章节 DTO，正文无需切换章节即可出现。
- 已确认 `retry_failed` 只重生成失败场景；成功场景事件显示“成功，复用已有结果”。显式 `regenerate_rewrite` 仍是整章重写。
- 代码提交：`4a983cc fix: expose rewrite scene outcomes and refresh completed content`。

## Recent Actions
- 更新 `workbench-bridge.ts`、legacy Progress/pipeline 资源、Progress 补丁脚本和两组回归测试。
- 通过 UI typecheck、workbench 46/46、execution 40/40、UI unit 135/135。
- 生成 UI、Windows EXE/MSI/NSIS 和 Android arm64 Release APK。
- 关闭旧桌面包后启动最新 EXE，在真实暂停自动项目“戏处理女仙相伴的这一周目 - 业卿”中从内容总结切到 AI 改写，并打开章节验证正文立即显示。
- 并行代理 `/root/desktop_acceptance_diagnosis` 只读确认旧 EXE 是资源滞后的根因，并复核了自动模式导航与失败场景重试语义。

## Changed / Relevant Files
- `apps/ui/src/workbench-bridge.ts`: rewrite task rows, scene outcome states, successful-scene reuse, and task label formatting.
- `apps/ui/public/workbench/assets/Progress-DLX7DR-T.js`: generated legacy stage navigation and selected-chapter refresh.
- `apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js`: generated active-task store retention and distinct task keys.
- `scripts/patch-legacy-progress.mjs`: reproducible generated-bundle patches, including post-completion selected-chapter hydration.
- `apps/ui/test/workbench.test.mjs`, `apps/ui/test/workbench-execution.test.mjs`: static and execution regressions.

## Validation
- `npm.cmd --prefix apps/ui run typecheck` -> passed.
- `node --test apps/ui/test/workbench.test.mjs` -> 46/46 passed.
- `node --test apps/ui/test/workbench-execution.test.mjs` -> 40/40 passed.
- `npm.cmd --prefix apps/ui run test:unit` -> 135/135 passed.
- `npm.cmd run build:ui` -> passed; public/dist Progress SHA-256: `D8C6048F6356E7B81B710AEC24CE0EC375F7C8B985BF4088E9F5FBB0E6975BCD`.
- `npm.cmd run build:desktop:installer` -> passed. EXE `BC0EC8F846E70040C123A8939F5A74ACE2AAE45B73C88217C118C8FCC79C75A3`; MSI `82EDEF6FE5D6CC89A735AB534BC3CAC56D240220FC308ACE7B439515074A7965`; NSIS `B3E0475F14C1192B05B95CBBC7EB100D082F2E688F408F67D70D99822CFEB3B7`.
- `npm.cmd run build:android:release` -> passed; arm64 APK SHA-256 `E67E776DDFC26A7ACEAB603DF927E6166593B8508FE132D9E3201AE81F96C633`; APK Signature Scheme v2 passed; signer digest `9BD96C4A9F3540C540E7049B98F6D49DBE4644EC97F1FFC241F299074B819FB7`.
- `git diff --check`, patch script syntax and idempotent patch run -> passed.

## Blockers / Risks
- none

## Next Steps
1. Push `main` and verify `origin/main` contains `4a983cc` plus the documentation commit.
2. Keep the generated artifacts in their ignored build directories for release distribution.

## Notes For Next Session
- Tauri embeds `apps/ui/dist` into the executable; changing `apps/ui/public/workbench` alone does not update an already running EXE. Always rebuild the UI before desktop or Android packaging.
- The latest desktop runtime window is open on the real project’s AI rewrite stage after acceptance.
