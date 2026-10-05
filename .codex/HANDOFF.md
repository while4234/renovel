# Project Handoff

Last updated: 2026-10-05 14:30 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: ready_for_review

## Current Goal

Ensure gaz scenes that were successfully identified are conservatively approved by default, and remain approved when the legacy workbench navigates back into identification or rewrite after a completed run.

## Current Position

- `apps/ui/src/workbench-bridge.ts` now has `persistDefaultSceneReview`, which persists decisions for every source-bound candidate after identification completes. Valid uniquely located candidates are approved; unresolved anchors and disabled categories are rejected.
- The summary completion path persists the review before advancing. The summary regeneration path re-applies decisions only for regenerated chapters while retaining existing decisions for other chapters.
- `goto_stage` now restores the default review whenever the target is identification/rewrite-or-later and the latest summary run is terminal with durable identification results. If persistence fails, navigation stops with `SCENE_APPROVAL_FAILED` instead of silently entering rewrite with no approval.
- Existing rewrite execution still validates candidates and posts its own review request, so this change does not bypass source-bound authorization or change the `replacements[]` contract.

## Live Acceptance

- Rebuilt and opened `D:\workspace\reNovel\target\release\renovel-native.exe` through native Computer Use with no command-line arguments.
- In gaz, summary/identification showed `6/6` chapters complete, `3` chapters needing rewrite, and the UI displayed two identified scene markers for Chapter 2.
- Navigating from the completed summary stage to identification through the packaged UI created approved-scene revision 8. Read-only SQLite verification showed the current set contains all eligible chapters (`chapter-2`, `chapter-4`, `chapter-5`), 11 approved records, and no rejected records. The prior partial revision was superseded.
- No template revision, template snapshot, project settings, source text, or rewrite output was edited by this fix.

## Changed / Relevant Files

- `apps/ui/src/workbench-bridge.ts`: default review persistence and stage-navigation guard.
- `apps/ui/test/workbench.test.mjs`: regression coverage for completion and stage-navigation approval persistence.
- `.codex/HANDOFF.md`: this checkpoint.

## Validation

- `npm.cmd --prefix apps/ui run typecheck` -> passed.
- `npm.cmd --prefix apps/ui run test:unit` -> 33 tests passed.
- `cargo fmt --all -- --check` -> passed.
- `cargo test -p renovel-server` -> 23 library tests, 3 binary tests, and doc tests passed.
- `git diff --check` -> passed.
- `npm.cmd run build:desktop` -> passed; output `target/release/renovel-native.exe`.
- Native Computer Use acceptance -> passed for the real gaz stage transition and durable approval-set verification.

## Blockers / Risks

- Chapters with no source-bound candidates remain intentionally excluded; this fix does not authorize full-chapter rewriting.
- Existing untracked files (`.codex/gaz-ch4-plan.json`, `.codex/scene-candidates.json`, and `docs/rebuild-plan/rewrite-quality-prompt-experiment.md`) are user-owned/pre-existing and must not be staged.

## Next Steps

1. Commit the bridge, regression test, and handoff update.
2. Update `GIT_NOTES.md` with the new commit and validation evidence.

## Notes For Next Session

- Do not store credentials, raw prompts, or generated chapter prose here.
- Stable runtime data is under `C:\Users\RondleLiu\.renovel-data`; read it read-only for verification.
