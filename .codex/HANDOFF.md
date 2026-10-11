# Project Handoff

Last updated: 2026-10-11 14:30 +0800
Project root: `D:\workspace\reNovel`
Branch: `main`
Status: ready_for_review

## Current Goal

修复恢复旧自动任务时总结阶段被 `summary-chapter-regeneration` 遗留锁卡住的问题，并让所有模式的开始/暂停/强制关闭恢复共用项目级状态清理；完成双端 Release 构建并推送。

## Current Position

已在服务端增加项目级执行状态恢复事务。开始流程先清理脱离 worker 的旧锁，发现活跃总结运行时先请求停止，最后强制回收残留的总结、流水线租约和项目操作锁；已完成的总结、识别、改写版本保留，处理中章节回到可继续的 queued 检查点。自动模式的单章节总结/识别重试遇到同项目锁时会等待当前重试完成，不再把并发锁冲突误报为 `SUMMARY_RETRY_FAILED`。

## Recent Actions

- Added `POST /api/projects/{project_id}/execution/recover` with optional `force=true` and wired it into `start_pipeline`, rewrite starts, failure retries, and skip actions.
- Added storage coverage for stale paused locks and force recovery of an active orphaned summary run; added HTTP recovery-route coverage.
- Added bridge coverage that verifies safe and forced recovery calls happen before a new pipeline start.
- Rebuilt UI, Windows desktop Release, and Android arm64 Release packages.

## Changed / Relevant Files

- `crates/storage/src/lib.rs`: project-scoped durable execution recovery and regression tests.
- `apps/server/src/lib.rs`: recovery route/query and HTTP regression test.
- `apps/ui/src/workbench-bridge.ts`: shared start recovery sequence and serialized automatic summary retry lock handling.
- `apps/ui/test/workbench-execution.test.mjs`, `apps/ui/test/workbench.test.mjs`: bridge/static regression coverage.
- `GIT_NOTES.md`: release and validation record.

## Validation

- `cargo fmt --all -- --check` -> passed.
- `cargo test --workspace --no-fail-fast` -> passed (all workspace suites).
- `npm.cmd run lint` -> passed.
- `npm.cmd --prefix apps/ui run typecheck` -> passed.
- `npm.cmd --prefix apps/ui run test:unit` -> 97/97 passed.
- `npm.cmd run build:ui` -> passed.
- `npm.cmd run build:desktop` -> passed; EXE SHA-256 `F497C31E33F91B8A81775016E6F4A9FB6ACB9D6EC1D9AAF23D448B4BEC3AFF3B`.
- `npm.cmd run build:android:release` -> passed; APK SHA-256 `97181E6BB2C57EB2A24954174D0A254A531C1F05094A1C76A3CBD03F8BB29CEC`; APK v2 signature verified.
- `npm.cmd run release:check -- --strict` -> passed.

## Blockers / Risks

- Existing unrelated compiler warnings remain in `load_snapshot_template` and `SyncCoordinator::new`.
- The local native desktop launch helper was blocked by execution policy during this pass; storage, HTTP, bridge, and full workspace tests cover the new recovery behavior. Existing prior Android/Windows real reader and restart smoke evidence remains recorded in the preceding handoff/GIT notes.
- `.codex/` diagnostics, generated targets, databases, novels, credentials, and other untracked artifacts must stay unstaged.

## Next Steps

1. Review the staged diff and commit the recovery fix.
2. Push `main` to `origin` and record the final commit hash here and in `GIT_NOTES.md`.
3. If desired, install the two release artifacts and repeat the existing emulator/desktop UI smoke using the new recovery endpoint.

## Notes For Next Session

- The recovery endpoint is intentionally project-scoped. `force=false` leaves active durable runs untouched; `force=true` is called only after the bridge's stop/drain attempt and fences the project's remaining state.
- Do not stage `.codex/` artifacts or runtime data.
