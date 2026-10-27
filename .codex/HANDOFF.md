# Project Handoff

Last updated: 2026-10-27 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: ready_for_review

## Current Goal
Design intelligent character merging with the default summary model, at most 10,000 input tokens per request, cross-batch comparison, a two-column review list with checked alias rows, and one confirmed batch merge. Improve the default summary prompt for future new projects.

## Current Position
Design and current-code audit complete; implementation has not started. The plan, handoff and Git notes are the only intended tracked changes from a92b1cf. No model requests, real-project merges, summary changes or native acceptance were performed in this task.

## Recent Actions
- Read existing character identity parsing, automatic reconciliation, manual merges, asset redirects, summary request construction, template selection and release requirements.
- Inspected the actual desktop database read-only to identify the real project with the most completed summaries and characters; private selection metadata is in `.codex/tmp/character-merge-audit-20261027/selection.json`.
- Ran eight isolated boundary probes using the production Rust storage/domain crates; output is `.codex/tmp/character-merge-audit-20261027/output.log`. These are code-analysis probes, not functional acceptance or test novels for delivery.
- Confirmed three existing protections: shared aliases, unlabeled parenthetical alias hints, and similar names remain distinct in the tested cases. Reproduced four risky merges involving generic names, slash pairs, removed disambiguating parentheses and a generic explicitly labeled alias. Also reproduced canonical-name choice favoring an explicit alias declaration over frequency.
- Applied user corrections to the design: long aliases in the screenshot came from manual merges; deterministic merging prioritizes precision over recall; the first-person narrator defaults to one person throughout a novel.
- Latest scope: change only the default summary prompt for future new projects. No retrospective summary cleanup, no character eligibility gates, no elaborate narrator registry or character-schema redesign. Complex inclusion/identity judgments belong to the model.
- User clarified that shared identity state is necessary across batches. Confirmed existing canonical character/occurrence/redirect records; the design reuses them and adds only task-level runs, batches and proposals with stable member IDs and a provisional canonical target.

## Changed / Relevant Files
- `docs/character-intelligent-merge-plan.md`: complete agreed design, prompt draft, current-code findings and real-project acceptance plan.
- `.codex/HANDOFF.md`, `GIT_NOTES.md`: documentation-only handoff and delivery state. No runtime source or configuration changed.
- `apps/ui/src/workbench-bridge.ts`: baseTemplate summaryPrompt, default template resolution and new-project template copies. A configured saved default exists, so editing only the fallback string is insufficient.
- `apps/server/src/lib.rs`: summary_prompt uses the selected template; keep the three-field summary JSON contract.
- `crates/domain/src/illustrations/identity.rs`: alias parsing and normalization.
- `crates/storage/src/illustrations/identities.rs`, `identity_recovery.rs`: automatic/manual merging, redirects and asset ownership.
- `apps/ui/src/illustrations/character-merge.tsx`, `workspace.tsx`: existing merge flow and integration point.
- `AGENTS.md`, `docs/skin-system.md`: future serial Windows/Android builds, installed acceptance and CI delivery rules.

## Validation
- Eight production-code boundary probes ran successfully from the ignored standalone audit crate; observed behaviors are evidence of current rules, not passing tests of a new feature.
- Database inventory was read-only; original projects/templates/models were not mutated.
- Full `npm.cmd run check:ci` passed: lint/typecheck/contracts, UI313 passed with118 optional browser skips, skin25 passed, Rust487 passed/1 existing ignored/0 failed, server/UI build. Log: `.codex/tmp/character-merge-audit-20261027/check-ci.log`.
- Not run: native builds, installed UI acceptance or live model analysis; this task changes design documentation only.

## Blockers / Risks
- Default model is supplied through a custom provider route. Implementation must verify its tokenizer/counting support to enforce a true 10,000-token input ceiling; the existing chars().count() estimate is insufficient as a general guarantee.
- Same-name identity aggregation currently assumes a unique normalized name per project. Better prompt naming can reduce generic collisions; do not claim it proves all same-name observations identify the same person.
- Cross-batch candidate retrieval must cover the whole project. Completion of candidate analysis is not a guarantee of exhaustive pairwise recall.

## Next Steps
1. Implement the agreed scope if development is requested: improve the actual selected default summary template plus fallback text, without altering existing project snapshots or summaries.
2. Add a model-backed merge analysis service with token-aware batches, global candidate retrieval and cross-batch review; present main names chosen by integer chapter frequency and individually selectable aliases.
3. Apply selected source-to-target mappings atomically using existing merge semantics, optimistic snapshot/revision checks and idempotency; preserve manual aliases and frozen image-generation history.
4. Use the selected real, extensively summarized desktop project for installed one-click merge acceptance and original-text accuracy review. Test the new prompt in a new project sourced from a real manuscript, never a fabricated acceptance novel.
5. For implementation delivery, follow serial Windows installer -> Android release -> release:check, installed native layout matrices, desktop functional smoke, full check:ci, commit/push and exact-commit terminal CI monitoring.

## Notes For Next Session
- Original request is a complete design; do not claim the feature was delivered or default prompts were edited in this turn. Use the saved design as the implementation reference.
- Narrator prompt: normalize narrative first-person identity as `叙述者（我）` when the real name is unknown; quoted dialogue's first-person pronouns refer to their speakers. Let the model judge explicit POV changes and identity evidence.
- Prompt selection: retain plot-relevant recurring or important unnamed individuals with specific stable labels; omit incidental extras and generic crowds from the character list without deleting relevant plot/keyEvents.
- Existing summarized novels are outside the prompt-cleanup scope. The separate intelligent-merge acceptance still uses the user's real existing large project.
- Prior completed budget release remains at a92b1cf; its native acceptance and package evidence remain under `.codex/acceptance-image/20261027-budget/`. Do not reopen or roll back that work.
- Exact documentation commit, push result and terminal CI URL/conclusion are recorded in ignored `.codex/tmp/character-merge-audit-20261027/delivery.json` after publication. Optional browser skips are not native acceptance.
