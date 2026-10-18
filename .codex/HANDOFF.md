# Project Handoff

Last updated: 2026-10-18 22:04 +0800
Project root: D:/workspace/reNovel
Branch: main
Status: ready_for_review

## Current Goal
完成改写阶段的可恢复执行：模型或模板切换后保留成功场景，分配和场景拥有独立 checkpoint 与重试状态，进度事件完整显示，章节批注按选中章节隔离。

## Current Position
- 结构绑定已从模型/模板生成上下文中拆出；已有成功场景可在新模型/模板下复用。
- 服务端 `rewrite_checkpoints` 表和 GET/POST/DELETE API 已接入 UI；场景成功、失败和字数分配都会幂等保存。
- Start 会清理未完成任务的失败状态和重试计数；retry_failed 只重试未完成场景；regenerate_rewrite 清除章节全部 checkpoint。
- 进度日志把 provider 槽位占用和显示可见性分离，多窗口字数分配事件在自动和半自动模式可见。
- 场景批注通过 chapterId 加载、过滤和竞态校验，避免同标题或迟到请求串章。

## Recent Actions
- 完成执行核心、服务端 checkpoint、事件显示、章节批注四条并行开发线并合并。
- 增加模型/模板切换、冷恢复、独立重试、字数分配事件和双章节批注测试。
- 更新 UI 单测脚本，纳入 `rewrite-events.test.mjs`。
- 提交 `c073ce7`；批注修复提交为 `5be2f78`、`c342ae2`；已有同步基础提交保留在历史中。
- 重新构建 UI、Windows EXE/MSI/NSIS 和 Android arm64 Release APK；代码提交已推送到 `origin/main`。

## Changed / Relevant Files
- `apps/ui/src/workbench-bridge.ts`: 结构绑定、checkpoint 恢复/写入、重试清理和事件可见性。
- `apps/server/src/lib.rs`: 改写 checkpoint HTTP 路由。
- `crates/storage/src/lib.rs`: `rewrite_checkpoints` 存储、幂等保护和测试，已在前序同步提交中。
- `apps/ui/public/workbench/bridge.js`: chapterId 批注筛选和异步竞态保护。
- `apps/ui/test/workbench-execution.test.mjs`: 执行恢复、模型切换和服务端 checkpoint 交互测试。
- `apps/ui/test/merge-reader.test.mjs`: 双章节批注隔离与迟到响应测试。
- `apps/ui/test/rewrite-events.test.mjs`: 事件可见性契约测试。

## Validation
- `npm --prefix apps/ui run typecheck` -> passed.
- `npm --prefix apps/ui run test:unit` -> 160/160 passed.
- `cargo test -p renovel-storage --lib` -> 57/57 passed.
- `cargo check -p renovel-server` -> passed with existing dead-code warnings.
- `git diff --check` -> passed.
- `npm run build:ui` -> passed.
- `npm run build:desktop:installer` -> passed; EXE/MSI/NSIS artifacts regenerated.
- `npm run build:android:release` -> passed; APK v2 signature verification passed and embedded annotation bridge assets were checked.

## Blockers / Risks
- Working tree still contains pre-existing `.codex` artifacts and unrelated native/sync files; do not reset or stage them.
- Physical Android and live desktop UI acceptance were not rerun after packaging; package generation, APK signature, and embedded-asset checks passed.
- Pre-existing tracked sync changes in `crates/storage/src/lib.rs` and `crates/storage/src/sync_package.rs` remain local and were intentionally excluded from the rewrite push.

## Next Steps
1. Review `c073ce7` and the two annotation commits together.
2. Install the regenerated Windows and Android artifacts for final product acceptance of model switch, restart, event display, and chapter selection.
3. Keep unrelated sync/native dirty files isolated.

## Notes For Next Session
- The server checkpoint API uses `/api/rewrite/checkpoints` with `projectId`, `sourceId`, `sourceRevision`, `splitRevision`; allocation uses `windowId: "__allocation__"`.
- Existing successful checkpoint rows are protected from ordinary failed updates; explicit regeneration deletes them first.
