# Project Handoff

Last updated: 2026-10-05 12:00 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: ready_for_review

## Current Goal

Fix the mismatch where a chapter summary mentions events but the legacy workbench shows no executable/approved scene, without bypassing source-bound scene authorization or changing templates.

## Current Position

- Root cause found in `apps/server/src/lib.rs`: identification prompt assembly used `summary_json.or(candidate_json)`, so once a summary existed the previous candidate context was silently dropped. Summary and candidate context are now sent separately with distinct recall/deduplication instructions.
- Root cause of the visible 400 during “恢复改写” was in `apps/ui/src/workbench-bridge.ts`: the backend query expects an array (`chapterIds[]=...`), while the compatibility handler sent a scalar (`chapterIds=...`). This is fixed.
- The legacy `update_chapter` command now checks the current summary run and source-bound candidate set. A no-scene chapter returns `NO_APPROVED_SCENE` with a clear message; it cannot authorize a full-chapter rewrite by toggling a local badge.
- Live gaz reruns for chapters 0, 1, and 3 completed summary + identification successfully but produced zero source-bound candidates. Their summaries contain context/investigation facts, not an in-scope scene window, so no rewrite model request was sent for them.
- Existing gaz chapters 2, 4, and 5 remain the eligible rewrite set. Candidate identification and approval are separate: candidates may be `unreviewed` until the review/Continue action persists the approved scene set. This is intentional source-bound gating, not a summary failure.

## Recent Actions

- Added a regression test proving summary and previous candidates both remain in the identification prompt.
- Added a regression test for `update_chapter` array-query handling and `NO_APPROVED_SCENE` behavior.
- Rebuilt `D:\workspace\reNovel\target\release\renovel-native.exe` after the UI fix.
- Native Computer Use reopened the rebuilt executable, entered gaz, selected the 引子 chapter, and clicked 恢复改写. The UI now shows the explicit no-approved-scene message instead of `请求失败 (400)` or `UNSUPPORTED_COMMAND`.
- No template revision, template snapshot, project settings, source text, or rewrite result was modified by this fix.

## Changed / Relevant Files

- `apps/server/src/lib.rs`: keeps the reNovel output override adult-neutral; separates summary/candidate prompt context and adds tests.
- `apps/ui/src/workbench-bridge.ts`: handles legacy `update_chapter` safely and uses `chapterIds[]`.
- `apps/ui/test/workbench.test.mjs`: compatibility regression coverage.
- `apps/ui/public/workbench/`: bundled legacy UI consumed by the desktop build; source bridge changes are included by `build:desktop`.

## Validation

- `cargo fmt --all -- --check` -> passed.
- `cargo test -p renovel-server` -> 23 library tests, 3 binary tests, doc tests passed.
- `npm.cmd --prefix apps/ui run typecheck` -> passed.
- `npm.cmd --prefix apps/ui run test:unit` -> 31 tests passed.
- `npm.cmd run build:desktop` -> passed; output `target/release/renovel-native.exe`.
- Native UI acceptance -> passed for the corrected no-scene guard; no model rewrite was triggered for chapters without candidates.

## Blockers / Risks

- The three remaining gaz chapters have no source-bound candidate windows after live identification. Generating adult text for them would require a separate product decision to allow full-chapter rewriting without approved source anchors; do not silently add that behavior.
- Existing untracked files (`.codex/gaz-ch4-plan.json`, `.codex/scene-candidates.json`, and `docs/rebuild-plan/rewrite-quality-prompt-experiment.md`) are user-owned/pre-existing and must not be staged.

## Next Steps

1. If the user wants eligible chapters rewritten, use the identification Continue/review action so the approved scene set is persisted, then run the rewrite stage.
2. If the user wants no-scene chapters rewritten anyway, get an explicit decision on relaxing the source-bound contract before changing code.
3. Keep `GIT_NOTES.md` current after committing the two source files and the UI test.

## Notes For Next Session

- Do not store credentials, raw prompts, or generated chapter prose here.
- The direct HTTP query form for scene filtering is `scene-candidates?chapterIds%5B%5D=<chapter-id>`; a scalar query returns HTTP 400.
