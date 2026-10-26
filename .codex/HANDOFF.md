# Project Handoff

Last updated: 2026-10-26 22:24 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: ready_for_review

## Current Goal
Deliver character portrait batch generation and per-character/style existing-portrait skipping together with the other window's scene batch/default-dimension/random-selection changes. The user explicitly authorized this integrating window to commit and push all intended source to origin/main after combined acceptance.

## Current Position
- Accepted implementation commit: ca3b338. Combined implementation, serial native release builds, installed native acceptance and final complete check:ci are passing. Android provider functionality remains user-owned.
- Character batches support multi-style text generation, per-character image references, exact occurrence thresholds, cross-page selection, skip previews, persistent progress, retries/cancel/recovery, idempotency and reservations. Batch output never chooses a primary portrait automatically.
- Scene changes are retained: capability-verified portrait defaults, category-prioritized per-chapter random selection and optional skipping of illustrated chapters. Earlier handoff failures are resolved.
- Publication head and exact-head terminal CI result are recorded in the ignored acceptance directory's delivery.json after pushing. Consult that receipt and Git history; do not infer success from push alone.

## Recent Actions
- Extended domain/storage/server/contracts/bridge-facing DTOs and UI; legacy scene requests/records retain defaults. Character rows share batch progress infrastructure and do not create scene placements.
- Native acceptance found raw model DTO labels bypassing normalization in the new selector. Fixed the client, added a regression, rebuilt both packages and repeated acceptance.
- Windows installed smoke: 3 characters x 2 styles yielded 3 successful images + 3 skipped items, exactly 3 prompt and 3 image calls to the local simulator. Skipped attempts stayed zero, selected characters' primary portraits stayed unchanged, notifications reopened the correct batch, and restart caused no additional calls.
- Captured native config, selection, occurrence dialog, reference/preview and progress states under light/dark/system/custom glass. Android progress uses an explicitly terminal layout fixture, not an Android provider-run claim.
- Removed the task-owned Windows fixture project and soft-deleted its two temporary models; stopped the local simulator and test installation. Original custom theme retained. Android returned to 390x844 and original dark theme; task-owned emulator stopped.

## Changed / Relevant Files
- apps/server/src/illustrations/{character_batches.rs,batch_execution.rs,categories.rs}, illustrations.rs; corresponding illustration tests.
- crates/domain/src/illustrations.rs; crates/storage/src/illustrations/{character_batches.rs,batch_history.rs,history.rs}; crates/application/src/illustrations.rs.
- apps/ui/src/illustrations/{character-batch-generation.tsx,character-batch-selection.ts,appearance-selection-dialog.tsx,generation-settings.tsx,use-character-dimensions.ts,use-illustration-modal.ts,client.ts,workspace.tsx,background-jobs.tsx}.
- Scene batch/random/dimension helpers, shared styles, generated workbench bundles and model-catalog VM regressions.
- contracts/illustration.schema.json, generated packages/contracts/src/illustration.ts; AGENTS.md and package scripts for full CI gates.

## Validation
- Final serial builds: build:desktop:installer -> build:android:release -> release:check, all passed; logs ending -final.log in evidence root.
- Final npm.cmd run check:ci passed after native acceptance: UI 302 passed / 104 environment-skipped / 0 failed; skin 25 passed; Rust workspace 480 passed / 1 existing ignored / 0 failed; lint, typecheck, 109 definitions / 42 HTTP / 5 bridge contract verification, server/UI build passed.
- Additional rendered Chrome/client regressions: 70 passed, 0 skipped (browser-final.log). Native acceptance is separately recorded, not inferred from tests.
- Windows requested matrix: 768x1024, 960x640, 1024x768, 1280x800, 1440x900. Native minimum width constrains the first to actual CSS 944x1024 / physical 946x1026. Other sizes match CSS requests; DPR 1, safe area 0.
- Android native matrix: 320x740, 390x844, 402x874, 440x956, 844x390; occurrence dialog also at resized 320x280. DPR 1, safe areas 24px top/bottom. This compressed-height check is not an automated IME test.
- Evidence: .codex/acceptance-image/20261026-character-batch/acceptance-receipt.json, windows-functional-result.json, windows-after-restart.json, packages/sha256.json and native screenshots/metrics. Scene-window evidence remains in 20261026-random-selection/; final combined artifacts supersede its older packages.
- Final NSIS SHA-256: 7015ae1cda15ebc9ae2f5e5e450868ab6adc2f9e78fe45a68e9f7d076c487877.
- Final APK SHA-256: 503feafdbd747fd45f06736b433f1cc687b3a71a91140c032a7ce7f2914fbea2.
- Portable EXE: 55c6b7cdc11974d9fdb1d157b4c93c68749409683a669378e9526c7a73bf5725. MSI: 0d6ac85b14582567e7298f55fcb8dc525974482ed874765239255b66048c3910.

## Blockers / Risks
- No known implementation or native layout blocker. Android real-provider functionality is reserved for the user's test; Windows smoke used a local simulator and neutral fixture data.
- Default CI skips browser-dependent UI tests without the optional Playwright module; relevant rendered regressions were run separately with the bundled Chrome runtime.

## Next Steps
1. Read delivery.json for the exact publication head and terminal remote CI conclusion.
2. User may test Android real-provider generation with the preserved final APK.

## Notes For Next Session
- Both native builds rewrite apps/ui/dist; never overlap builds. Final packages were built from the accepted worktree before its source commit; subsequent tracked edits only record delivery.
- Batch state is local runtime data; assets retain existing backup/sync behavior. Unknown image outcomes require review and must not automatically resend. Successful/skipped items never restart.
- Keep packages, screenshots, logs, databases and fixture helpers ignored. No subagents were used. gh authentication is stale; use the scoped GitHub API helper without printing credentials when necessary.
