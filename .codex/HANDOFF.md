# Project Handoff

Last updated: 2026-10-16 23:15 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: ready_for_review

## Current Goal

修复自动模式并发改写中因模型返回不完整字数分配而导致的章节失败，并将修复编入桌面与 Android 包后验收。

## Current Position

服务端现在把字数分组视为可选优化：模型响应完整且通过 source-bound 校验时保留模型分组；响应缺窗口、重复窗口或不是 JSON 时，回落到本地冻结预算的逐窗口分组。计划自身不一致仍返回请求错误。

## Recent Actions

- 阅读用户截图，确认错误为 `allocation must cover every planned window exactly once`。
- 检查 `rewrite_model_parts` 与并发调度，未发现并发槽位丢窗口；根因是模型分组响应不完整，现已补上安全降级。
- 新增服务端回归测试覆盖缺失窗口和预算不可被模型修改。
- 重建 UI、Windows EXE/MSI/NSIS 和 Android arm64 Release APK。
- 启动桌面包；安装并启动 Android APK，等待 WebView 加载后显示项目工作台。

## Changed / Relevant Files

- `apps/server/src/lib.rs`: 分配响应安全降级与回归测试。
- `GIT_NOTES.md`: 本次根因、修复、验证与包哈希。
- `.codex/HANDOFF.md`: 当前交接状态。
- `apps/ui/src/workbench-bridge.ts` 及相关生成资产：本窗口开始前已有未提交改动，未由本修复修改。

## Validation

- `cargo fmt --package renovel-server -- --check` -> passed.
- `cargo test -p renovel-server` -> 42 library + 3 binary passed.
- `npm --prefix apps/ui run typecheck` -> passed.
- `npm --prefix apps/ui run test:unit` -> 137 passed.
- `npm run test:contracts` -> passed.
- `npm run build:desktop:installer` -> EXE/MSI/NSIS passed.
- `npm run build:android:release` -> arm64 APK passed; apksigner v2 passed.
- Package hashes are recorded in `GIT_NOTES.md`.

## Blockers / Risks

- No known blocker. The Android emulator initially showed a blank WebView during startup, then loaded the workbench after the WebView/native runtime finished initializing.
- Existing unrelated dirty UI/generated files remain outside this fix and must not be swept into its commit.

## Next Steps

1. Review the server diff and stage only `apps/server/src/lib.rs`, `GIT_NOTES.md`, and this handoff.
2. Commit the fix locally.
3. Run `git status --short` and report the commit plus package hashes.

## Notes For Next Session

- The fallback is safe because window coordinates and budgets remain owned by the deterministic plan; the provider can only choose grouping.
- Do not stage `.codex/`, user novel files, generated runtime data, or unrelated pre-existing UI changes.
