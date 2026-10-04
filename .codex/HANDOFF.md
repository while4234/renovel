# Project Handoff

Last updated: 2026-10-04 10:00 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: Summary/identification pipeline repair implemented, tested, rebuilt, and accepted through native Computer Use

## Current goal

Make the text-project summary workflow recoverable after a long-running model call or a stop request, show the exact failed chapter and stage, distinguish content summary from scene identification in events, and finish the current `test` project through the real desktop UI.

## Root cause and fix

- The legacy bridge emitted both stage-2 content-summary and stage-3 scene-identification updates with only a numeric stage, so the UI could not explain which model operation was active or which chapter failed.
- Stop returned before the durable server worker had settled its in-flight chapter. The UI could remain visually busy while the run stayed `stopping` and the chapter stayed `processing`.
- The bridge now carries `stageName`/`operation`, collects `failedChapterIds` and per-stage `failureDetails`, renders failed chapter names and error text, and exposes retry actions for summary and identification failures.
- Stop immediately releases the UI state and sends a durable stop request. Summary executions use a cancellation fence. The storage/application layers settle a stopped run after worker drain by requeueing processing stages and moving the run to `paused`, so Continue can safely retry it.
- The identification panel shows the true stage-3 completion count and names every unfinished chapter; rewrite-count badges remain separate.

## Relevant changes

- `apps/ui/src/workbench-bridge.ts`: stage-specific progress/failure data, cancellation fence, retryable error payloads, and distinct pipeline events.
- `apps/ui/public/workbench/assets/Progress-DLX7DR-T.js`: failed-chapter list, retry action, and stage-3 completion/unfinished-chapter panel.
- `apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js`: responsive cancel path and preserved event metadata.
- `apps/ui/public/workbench/assets/Progress-BU3DqSiX.css`: failure/progress styles.
- `crates/storage/src/lib.rs`: durable `settle_summary_stop` recovery transaction.
- `crates/application/src/summary.rs`: settle stopped runs after worker and single-chapter execution drains.
- `apps/ui/test/workbench.test.mjs`: regression checks for stage identity, failure details, cancellation, and UI retry wiring.

## Validation

- `npm.cmd run test:unit` passed after the source/backend/UI changes: full Rust workspace plus UI tests.
- `npm.cmd run test:contracts` passed.
- `npm.cmd run typecheck` passed.
- `git diff --check` passed.
- `npm.cmd run build:desktop` passed and produced `D:\workspace\reNovel\target\release\renovel-native.exe`; only the existing linker PDB collision warning appeared.
- Native Computer Use acceptance launched the rebuilt EXE, opened project `test`, resumed the previously stuck run, and let the remaining chapter finish. The UI showed `识别进度 10/10 章已完成`, `第九章：红温` changed from `处理中` to `需改写`, and the project returned to `待开始`.
- Direct SQLite verification showed run `completed`, `stop_requested = 0`, and all 10 chapters with both summary and identification status `succeeded`.

## Risks and next steps

- The 9 `需改写` labels are the next AI-rewrite queue; they are not summary or identification failures.
- The pre-existing unrelated `docs/rebuild-plan/rewrite-quality-prompt-experiment.md` remains intentionally unstaged.
- Before the final response, run self-evolution `dev-finish`, stage only intentional changes, and commit. Do not push unless explicitly requested.

Credentials, `.env` files, private keys, node_modules, Rust targets, generated runtime data, databases, and novel files stay untracked. Never stage API keys, tokens, prompt/template contents, or source/rewrite text.
