# Project Handoff

Last updated: 2026-10-15 02:30 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: automatic-mode rewrite/navigation and event-log fixes implemented and validated

## Current Goal
修复自动模式暂停/重启后的阶段导航，并让 AI 改写的单章重新改写共享自动模式并发池，使用最高用户优先级；将同一章节的多次改写模型调用合并成一个章节级事件。

## Current Position
- `apps/ui/src/workbench-bridge.ts` keeps explicit `regenerate_rewrite` requests inside a live automatic execution. The selected chapter clears its stale attempt, enters `manualRewriteQueue`, uses priority 5 in the project-local model pool, and is planned before ordinary rewrite backlog. Planning/word allocation still happens before scene generation; multi-scene calls retain parallel execution.
- Automatic execution wake-up and terminal checks preserve queued manual requests. Paused or restarted projects use the selected chapter IDs through the existing single-stage regeneration path without starting the whole automatic pipeline.
- `compactActiveTaskLogs` normalizes progress events by operation/chapter, so allocation, scene generation, and publication for one rewrite render as one `AI改写：章节` row.
- `scripts/patch-legacy-progress.mjs` and the generated Progress bundle keep identification and rewrite stage navigation available for paused automatic projects; the rewrite action is enabled from the selected rewrite stage.

## Changed Files
- `apps/ui/src/workbench-bridge.ts`
- `apps/ui/public/workbench/assets/Progress-DLX7DR-T.js`
- `scripts/patch-legacy-progress.mjs`
- `apps/ui/test/workbench.test.mjs`
- `apps/ui/test/workbench-execution.test.mjs`

## Validation
- `npm.cmd --prefix apps/ui run typecheck`: passed.
- `npm.cmd --prefix apps/ui run test:unit`: 135/135 passed.
- `node --test apps/ui/test/workbench.test.mjs`: 46/46 passed.
- `node --test apps/ui/test/workbench-execution.test.mjs`: 40/40 passed.
- `npm.cmd --prefix apps/ui run build`: passed.
- `git diff --check`, patch-script syntax checks: passed.

## Commit
- `0561196 fix: prioritize automatic single chapter rewrites`

## Blockers / Risks
- Existing unrelated tracked working-tree changes in the project settings/prompt assets and template editor remain untouched and unstaged. Existing `.codex/`, `assets/`, `novel/`, and diagnostic files remain untracked and were not staged.
- A full app restart cannot retain in-memory partial scene responses; the selected chapter is re-planned from durable source/scene state.

## Next Steps
- If the user reports a runtime-specific regression, reproduce against the automatic scheduler event stream and inspect the chapter-level priority/operation keys first.
