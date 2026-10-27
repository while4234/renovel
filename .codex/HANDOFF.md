# Project Handoff

Last updated: 2026-10-28 01:36 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
Deliver configurable character-merge input budgets (default 50,000) and a per-task text-model selector defaulting to the summary model.

## Current Position
Implementation, targeted regressions, serial native builds/installations, both native UI matrices, full check:ci and post-native release:check are complete. The real 964-chapter/4,283-character task completed at 0%/50,000 with the default summary model. All 71 final suggestions were independently reviewed: 27 selected, 44 excluded or unconfirmed, saved and reopened in the installed UI. No new merge was applied. Implementation `cefe662` is pushed and its exact-commit CI passed: https://github.com/while4234/renovel/actions/runs/40549682418. Final documentation checkpoint SHA/CI are recorded in ignored delivery.json.

## Recent Actions
- Added optional inputTokenLimit/modelId. New tasks default50,000; old snapshots missing the budget retain10,000. Task model ID/revision and budget survive resume/retry/restart.
- All analysis stages pack complete requests at85%; removed24-character/20-pair caps. Recount every retry; output8192 and excerpts unchanged.
- Production-planner comparison of identical4,283 real cards:10,000 ->104 discovery batches/max62 cards;50,000 ->8/max593. Both cover every card exactly once within85%.
- Installed Windows restart retained8 completed batches, model/revision and50,000. Continued same task; format-error splitting exercised.
- Provider timeout retained 16 completed batches; native resume finished 35 active batches (8 discovery/26 cross/1 verify), plus 10 superseded parents. Highest estimated input 42,522; reported 39,766. Native checkbox uncheck/recheck and reopening preserved the audited 27 choices.
- Explicit Gemini/100,000 on an existing24-chapter/40-character project completed2 batches/2 suggestions.5% admitted8 cards. Close/reopen retained one unchecked choice and the task model/budget. Fresh configuration reset to default summary model/50,000.
- Original projects, summaries, characters, occurrences, prior72 merges, global config and model records are unchanged. No new merge applied.
- Preserved the concurrent scene-annotation fix and CI repair through aab1ccf; that task is done.

## Changed / Relevant Files
- crates/domain/src/illustrations/merging.rs; crates/providers/src/token_budget.rs; crates/application/src/character_merging.rs: defaults, legacy snapshots and full-input packing.
- apps/server/src/illustrations/smart_merge.rs and smart_merge/tests.rs: selected saved text model and send/retry guards.
- apps/ui/src/illustrations/smart-character-merge.*: model/token configuration and task display.
- Contracts, generated bundle, application/storage/UI tests and cache-version assertions.
- docs/character-intelligent-merge-plan.md; GIT_NOTES.md: final acceptance evidence and package SHA-256 values.

## Validation
- Serial desktop installer, Android arm64 release and release:check passed; both freshly installed artifacts launched.
- 73 indexed native screenshots cover full config/review matrices and four themes; Android model picker, numeric IME and 320x280 scrolling passed. Windows 768 clamps to 944; restored 1280x800/custom and Android 390x844/dark. Temporary Android desktop-read bridge and task-owned reverse ports removed.
- Targeted application6/provider3/storage5/server3 tests passed. Real Chrome regression1 passed/0 skipped, repeated after native acceptance.
- Final check:ci passed: UI315 passed/120 optional browser skips, skin25 passed, Rust507 passed/1 existing ignored/0 failed, lint/typecheck/contracts/server/UI build. Separately Chrome regression1 passed/0 skipped; post-native release:check passed. First attempt failed on stale local-workspace Rust metadata; cleaned all local workspace dev artifacts and reran the complete gate, without changing source.
- Installed APK matches package hash. Installed NSIS EXE differs from portable only by3 bundle-marker bytes (NSS versus UNK).

## Blockers / Risks
- No implementation or acceptance blocker. The reviewed draft is saved without applying additional merges; the prior 72 confirmed merges remain byte-for-byte unchanged.
- Model suggestions still require human review, especially mixed historical generic records. No whole-book accuracy/recall percentage is claimed. Android business functionality is user-owned.
- Do not run Cargo from another checkout against the same target directory; this caused stale metadata collisions.

## Next Steps
1. User can inspect the saved 27-selection draft in the installed Windows app; no additional merge was applied by this configuration task.
2. Android business-function testing remains user-owned; layout and keyboard acceptance are complete.
3. For future source changes, follow serial native builds and full check:ci before pushing; consult the final delivery receipt for the exact accepted head.

## Notes For Next Session
- Evidence: .codex/acceptance-image/20261027-character-merge-token-limit/ (ignored). acceptance-receipt.json, native-image-index.json, review-selection-receipt.json and data-preservation.json contain final observations. Source chapters/audit helpers remain ignored. Immutable packages and all SHA-256 values are in the receipt and GIT_NOTES.md.
- Installed Windows is evidence-root/installed-windows/renovel-native.exe; CDP9367/current API11872. It shows the saved review draft. Android emulator-5556/CDP9377 is restored to its own backend, 390x844/DPR1/dark; no analysis is running.
- Sky native resize: system menu,11px/arrow,1px/Ctrl+arrow. Pass refreshed Window explicitly to JS helpers after restart; old closures retain stale handles.
- Existing watch-ci.py obtains gh credentials through the Git helper without printing them; inherited GITHUB_TOKEN is invalid. No subagents used.
