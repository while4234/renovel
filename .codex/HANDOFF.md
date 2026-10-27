# Project Handoff

Last updated: 2026-10-27 22:22 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
Deliver intelligent character merging through the default summary model with <=10,000 input tokens, durable cross-batch identity references, configurable appearance scope and atomic reviewed confirmation. Improve future default summaries without rewriting existing books.

## Current Position
Implemented and delivered in `7713e7b` on origin/main. Final v6 installed Windows/Android acceptance and full local check:ci passed. Exact implementation CI completed successfully: https://github.com/while4234/renovel/actions/runs/40518329909. The final documentation checkpoint changes no production code; its pushed SHA/CI receipt is kept in ignored delivery.json.

## Recent Actions
- Config opens first: default5%,0=all; user explicitly confirmed both canonical and alias records must meet the inclusive, unrounded threshold. Task scope is frozen and legacy drafts restore as0.
- Reused stable character IDs. Added bounded global candidate retrieval, direct canonical verification, durable checkpoints, three concurrent requests per wave, resume/cancel, saved selections and one transaction for confirmation.
- Largest genuine project:964 summarized chapters/4,355 records,571 completed batches plus9 superseded parents, highest estimated input8,514/reported7,714. Reviewed all90 proposals against original chapters; accepted72 and excluded18.
- Final installed desktop confirmation:72 sources into51 main records,4,355→4,283. Excluded18 and other4,232 untouched records match before-images. Names/aliases and chapter unions preserved. Native checkbox close/reopen, process restart, old-name search and idempotent retry passed.
- Fixed merge invalidating an otherwise-valid summary index and reparsing legacy records under new rules. Restored only the acceptance operation and repeated on v6. Regression covers refresh/reopen; existing summary-change invalidation remains tested.
- Actual default summary template and fallback updated. Genuine first-person3-chapter new-project test yields13/9/10 individual entries, narrator3/3 and important unnamed character retained. Original9 project snapshots and22,847 summary revisions unchanged.
- Final v6 dual-native config/review matrices, four themes, evidence and actual Android IME passed.41 stable screenshot/metrics entries indexed. Android390x844/density160 and desktop original custom skin restored.

## Changed / Relevant Files
- docs/character-intelligent-merge-plan.md: as-built decisions and native accuracy evidence.
- crates/application/src/character_merging.rs and character_merging/tests.rs: scoped snapshots, batches, retrieval and verification.
- crates/providers/src/token_budget.rs: counters, complete request budgets and measured OAuth reserve.
- crates/storage/src/illustrations/character_merges.rs and identity_recovery.rs: durable drafts, atomic apply, asset/scene semantics and retained valid index.
- apps/server/src/illustrations/smart_merge.rs: lifecycle routes and background worker.
- apps/ui/src/illustrations/smart-character-merge.tsx/.css: config/review/save/apply UI; tracked legacy bundles rebuilt.
- apps/ui/src/default-summary-prompt.ts: future extraction prompt; runtime default template also updated.
- crates/application/src/illustrations.rs: refresh/reopen regression and qualified-character context fixture.

## Validation
- Exact implementation remote CI: success for `7713e7b`; full lint/typecheck/contracts/tests/build passed.
- Serial build:desktop:installer, build:android:release, release:check passed; v6 packages installed/launched on both targets.
- Windows real-project function passed; Android native layouts passed, Android business-function acceptance remains user-owned.
- Separate post-native real-Chrome UI regression:1 passed,0 skipped. Full UI suite:313 passed/119 optional browser skips; skin25 passed. Skips are not native acceptance.
- Full check:ci passed: lint/typecheck/contracts, UI313/119 optional skips, skin25, Rust501 passed/1 existing ignored/0 failed, server/UI build. Targeted qualified-character context regression passed.
- Immutable packages/hashes: ignored packages-v6/SHA256.json. Installed Windows SHA2564360C34C15F050274F1B7E0E80A7227F087FDD4E6ED98023375089EC20CF3C56. Installed APK hash matches built APK.

## Blockers / Risks
- No known delivery or validation blocker. Implementation CI passed; final documentation checkpoint uses the same tested source.
- Model suggestions need review; bounded retrieval is not exhaustive all-pairs. Historical same-name records may mix different people; no retrospective demerge.
- Real project has no image/scene assets: empty collections preserved; populated migration covered by unit tests, not this real run.
- OAuth reserve is measured for the current route; future proxy changes require renewed accounting. Reported over-limit usage stops analysis.

## Next Steps
1. No remaining feature implementation or desktop acceptance work. Android business-function testing remains user-owned.
2. Consult ignored delivery.json for the final documentation checkpoint SHA/CI; implementation delivery receipt is retained separately as delivery-implementation.json.

## Notes For Next Session
- User authorized full implementation and real-project merge. Do not rerun model analysis or change accepted choices. No subagents.
- Evidence root: .codex/acceptance-image/20261027-character-merge/. Runtime IDs, original text, provider outputs, backups and detailed audit remain ignored.
- final-analysis-receipt.json, accuracy-decisions.json, post-merge-verification.json, post-restart-retry.json and original-project-integrity-final.json hold functional evidence. final-native-layout-index.json indexes41 stable states; Android uses the real desktop API via adb reverse for layout only.
- Installed Windows package: evidence installed-windows/. CDP9367 API port changes on restart; native.py rediscovers it. Refresh Sky window objects after restart. Windows min CSS width944 prevents requested768.
- Supplemental UI regression uses RENOVEL_PLAYWRIGHT_MODULE pointing at bundled dependencies/node/node_modules/playwright and RENOVEL_PLAYWRIGHT_CHANNEL=chrome.
- gh inherited GITHUB_TOKEN is invalid. Ignored watch-ci.py securely uses Git credential helper into child GH_TOKEN; never print credentials. delivery.json records exact pushed SHA/terminal CI.
