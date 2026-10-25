# Project Handoff

Last updated: 2026-10-25 10:20 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: ready_for_review

## Current Goal
让插图工作台支持手动输入提示词后保存为历史版本，并允许删除单条历史提示词。

## Current Position
实现已完成，等待最终 Git 提交。手动保存会创建不调用模型的提示词任务和首版草稿；历史删除通过现有同步安全的提示词墓碑机制完成。

## Recent Actions
- 增加 `POST .../illustration-prompt-drafts/manual`，保存手动提示词并持久化输入上下文。
- 增加 `DELETE .../illustration-prompt-drafts/{draftId}`，校验项目归属并广播删除事件。
- UI 在没有一键生成草稿时启用“保存提示词修订”，历史项增加“删除”并清理当前载入内容。
- 更新 Rust/TypeScript 契约与回归测试。

## Changed / Relevant Files
- `apps/ui/src/illustrations/generation-panel.tsx`: 手动保存和历史删除交互。
- `apps/ui/src/illustrations/client.ts`: 手动保存、删除和跨组件事件通知。
- `apps/server/src/illustrations.rs`: 手动保存及删除路由。
- `crates/application/src/illustrations.rs`, `crates/storage/src/illustrations/history.rs`: 项目归属校验和 durable tombstone。
- `contracts/illustration.schema.json`, `packages/contracts/src/illustration.ts`: HTTP 契约。
- `apps/server/src/illustration_tests.rs`, `apps/ui/test/illustrations.test.mjs`: 回归覆盖。

## Validation
- `npm run test:contracts` -> 97 definitions, 37 HTTP operations, 5 bridge commands passed。
- `npm --prefix apps/ui run test:unit` -> 278 passed, 94 environment-skipped, 0 failed。
- `npm --prefix apps/ui run typecheck` and `npm --prefix apps/ui run lint` -> passed。
- `node scripts/run-cargo.mjs test -p renovel-server manual_prompt_save_is_listed_and_can_be_deleted_independently -- --nocapture` -> passed。
- `node scripts/run-cargo.mjs test -p renovel-storage illustrations::history_tests -- --nocapture` -> 11 passed。
- Rust format check and `git diff --check` -> passed。

## Blockers / Risks
- None known. Prompt rows remain as internal immutable records with tombstones so sync cannot resurrect deleted history; visible history and load APIs exclude them.

## Next Steps
1. Review the scoped diff and create the local Git commit.
2. Update `GIT_NOTES.md` with the final commit and validation.

## Notes For Next Session
- Do not alter existing model, manuscript, asset, or native acceptance data for this UI/API fix.
