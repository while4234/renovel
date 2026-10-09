# Project Handoff

Last updated: 2026-10-09 16:30 +08:00
Project root: `D:\workspace\reNovel`
Branch: `main`
Status: done

## Current Goal

修复流水线停止后的配置保存竞态，并让改写流水线在切换模型或模板后从已完成章节的下一章继续。

## Current Position

已完成实现和回归验证。总结停止请求现在保持 `stopping`，直到真实 worker 操作锁释放；配置保存会等待锁释放并用最新设置修订重试。改写恢复会把设置变更导致质量标记为 `stale`、但仍保留 `current` 已发布正文的章节视为已完成检查点，跳过这些章节，只继续未发布章节。

## Recent Actions

- 修正 `Storage::reconcile_summary_run`，不再在 worker 仍持有项目锁时提前返回 `paused`。
- 增加存储回归测试，验证 `stopping` 阶段仍禁止设置保存，worker 锁释放后才允许保存。
- 工作台停止总结时等待 durable run 与设置锁真正稳定；配置写入遇到总结锁会停止/等待后重读最新设置并重试。
- 改写恢复新增已发布正文检查，兼容模型/模板修改后质量标记变为 `stale` 的 current revision。
- 增加前端回归测试，验证两章批次只对未完成的下一章发送改写计划、生成和发布请求。

## Changed / Relevant Files

- `apps/ui/src/workbench-bridge.ts`
- `apps/ui/test/workbench-execution.test.mjs`
- `crates/storage/src/lib.rs`
- `.codex/HANDOFF.md`
- `GIT_NOTES.md`

## Validation

- `node --test apps/ui/test/workbench-execution.test.mjs` -> 10 passed。
- `npm.cmd --prefix apps/ui run test:unit` -> 76 passed。
- `npm.cmd --prefix apps/ui run typecheck` -> passed。
- `node scripts/run-cargo.mjs test --workspace` -> passed。
- `node scripts/run-cargo.mjs test -p renovel-storage stopping_summary_run_keeps_settings_locked_until_worker_lock_releases -- --nocapture` -> passed。
- `node scripts/run-cargo.mjs test -p renovel-storage active_summary_run_blocks_settings_until_it_is_stopped -- --nocapture` -> passed。
- `rustfmt --edition 2024 --check crates/storage/src/lib.rs` -> passed。
- `git diff --check` on changed implementation/test files -> passed。
- Full `cargo fmt --all -- --check` remains blocked by the pre-existing unformatted `crates/text/examples/inspect_split.rs`; that file was not changed.

## Blockers / Risks

- Workspace contains unrelated pre-existing edits and untracked `.codex/` diagnostics; do not stage them.
- `crates/storage/src/lib.rs` also contains pre-existing sync changes; stage only the summary reconciliation and new test hunks.
- No push requested or performed.

## Next Steps

1. Keep unrelated workspace changes unstaged.
2. Continue from commit `129b457` if follow-up validation or release work is needed.
