# Project Handoff

Last updated: 2026-10-05 15:02 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: ready_for_review

## Current Goal

Make the real rewrite path honor explicit adult rules already present in the selected template/category prompts, while preserving source-bound windows, quality gates, rollback recovery, and template immutability.

## Current Position

- `apps/server/src/lib.rs` keeps the existing prompt order (`systemPrompt → commonPrompt → generic core → sorted category rules → output override`) and adds one short conditional execution sentence to the final application-owned override. It does not add adult vocabulary/rules or edit template records: when the selected template/category explicitly requires adult explicitness, the model may not downgrade that window to implication, atmosphere, or abstraction; when it does not, no adult content is added.
- `apps/ui/src/workbench-bridge.ts` now marks a too-short rewrite as an error/retry state and advances from rewrite to merge only after a post-run workspace refresh proves every requested chapter has a usable quality result. The legacy bundle has the corresponding 100%-complete quality-retry button fix, and `scripts/patch-legacy-progress.mjs` reapplies that patch on every UI build.
- Prior gaz Chapter 2 real run passed quality (+1,241 characters) but had no direct-adult markers because its two approved windows are mild/retrospective. This was not a missing template snapshot.

## Live Acceptance

- Rebuilt and opened `D:\workspace\reNovel\target\release\renovel-native.exe` through native Computer Use with no command-line arguments.
- Rolled gaz back to AI rewrite, selected Chapter 4, confirmed the stage reset, and clicked `重新改写`. The packaged UI completed `3/3`, showed `0` failures and `0` word-count failures, and displayed `6,748 → 8,188 (+1,440)` for Chapter 4.
- Read-only SQLite verification found the current Chapter 4 result `quality_status=passed`; sanitized marker counts were nonzero for direct adult body/action terms. No generated prose is stored in this handoff.
- The selected template remained `template_revision=3`, snapshot `ff78b098-f421-4200-8702-3b843135af39`, blob hash `98c0e6f2755c2becd231a574244c9c99a0966e6f4d028127febf33f0419914d4`; project settings/template snapshot were unchanged.

## Changed / Relevant Files

- `apps/server/src/lib.rs`: minimal conditional template/category explicitness execution override and regression assertions.
- `apps/ui/src/workbench-bridge.ts`: quality retry state and conservative post-run stage transition.
- `apps/ui/public/workbench/assets/Progress-DLX7DR-T.js`: generated legacy UI quality retry/continue fix.
- `scripts/patch-legacy-progress.mjs`: idempotent build-time legacy bundle patch.
- `apps/ui/package.json`, `apps/ui/test/workbench.test.mjs`: build hook and regression coverage.
- `.codex/HANDOFF.md`: this checkpoint.

## Validation

- `cargo fmt --all -- --check` -> passed.
- `cargo test -p renovel-server` -> 23 library tests, 3 binary tests, and doc tests passed.
- `npm.cmd --prefix apps/ui run build` -> passed.
- `npm.cmd --prefix apps/ui run test:unit` -> 33 tests passed.
- `git diff --check` -> passed.
- `npm.cmd run build:desktop` -> passed; output `target/release/renovel-native.exe`.
- Native Computer Use acceptance -> passed for real gaz Chapter 4 rewrite completion and direct-adult marker verification.

## Blockers / Risks

- Chapters with no source-bound candidates remain intentionally excluded; this fix does not authorize full-chapter rewriting.
- Existing untracked files (`.codex/gaz-ch4-plan.json`, `.codex/scene-candidates.json`, and `docs/rebuild-plan/rewrite-quality-prompt-experiment.md`) are user-owned/pre-existing and must not be staged.

## Commits

- `c93ea1c` `fix: preserve template adult execution intent`
- `644c479` `fix: persist default scene approvals on stage entry`
- `1e4f78a` `docs: record scene approval persistence validation`

## Notes For Next Session

- Do not store credentials, raw prompts, or generated chapter prose here.
- Stable runtime data is under `C:\Users\RondleLiu\.renovel-data`; read it read-only for verification.
