# Project Handoff

Last updated: 2026-10-27 23:33 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
Fix the mobile rewrite-result screen repeatedly showing/hiding scene annotations, first reproducing the cause.

## Current Position
The scene flicker fix, dual native builds/installations and native reading acceptance are complete. The HTTP fixture race is corrected and the fresh isolated full check:ci passed. Final pushed SHA and remote CI URL/conclusion are stored in the ignored delivery.json; cleanup.json records removal of the temporary worktree after successful verification.

## Recent Actions
- Confirmed title-only cache identity changed from title to resolved ID. The panel's own insertion then retriggered the observer and cleared it again.
- Old installed Android controlled title-only probe: 20 remove/add cycles and 40 annotation requests in 6 seconds; 186.75 px prose movement. Exact user handset not available.
- Retained the request selection key, scoped both title lookups to the displayed stage, bumped bridge/host resource versions.
- Initial remote CI at ff1f5d5 failed because an immediate mock completion released the project lock before the conflict assertion. The corrected HTTP test holds retry backoff, checks active state and cancels afterwards; 20 consecutive local repetitions passed.
- Fixed old optional browser fixture to load production reader helpers without dropping assertions. Post-native reader/browser suite:18 passed,0 failed,0 skipped.
- Native Windows saved-result reading, title-only mode, chapter switching, original/comparison and refresh/reopen passed; Android native display remained stable.
- Reviewed22 screenshots with actual CSS/physical/DPR/insets. Five requested sizes per platform and four themes; restored Windows1280x800/custom and Android390x844/dark.

## Changed / Relevant Files
- apps/ui/public/workbench/bridge.js: stable annotation selection key and displayed-title scope.
- apps/ui/public/workbench/index.html and apps/ui/src/workbench-entry.ts:20261027-scene resource version.
- apps/ui/test/merge-reader.test.mjs, merge-reader-ui.test.mjs, skin.test.mjs:regressions and entry assertions.
- apps/server/src/lib.rs: test-only correction of the parallel HTTP lock fixture.
- GIT_NOTES.md: validation, package SHA256, known layout limits and rollback scope.
- .codex/acceptance-image/20261027-scene-flicker/: ignored native receipts, traces, screenshots and immutable packages.

## Validation
- Serial Windows installer, Android arm64 release and release:check -> passed; installed artifacts verified.
- Final isolated check:ci with Node24.19.0 -> passed: UI315/120 optional browser skips; skin25; Rust501/1 existing ignored/0 failed; lint/typecheck/contracts/build.
- Separate post-native regressions ->18 passed,0 failed,0 skipped.
- HTTP lock regression ->20 consecutive passes; full CI rerun after this test-only correction. Native production source and accepted package hashes remain unchanged.
- Android business functionality -> user-owned, not rerun. No new provider call or stored chapter edit.
- APK SHA256:91fc3a2b8d72807185e69a2ea153c830ca969f56a1be42451d53755ffd2f3f43; full other hashes in GIT_NOTES.md and installed-hashes.json.

## Blockers / Risks
- No blocking regression. Exact user's handset not connected; controlled equivalent state reproduced the same panel loop.
- Pre-existing desktop944–1024 three-column layout compresses long quotes and clips some header/actions. This non-layout fix does not change that baseline.
- Windows768 request clamps to944. Android emulator DPR1/top24/bottom24; local desktop read API used for layout only.

## Next Steps
1. Install the immutable packages/renovel-arm64.apk on the user phone and check the original rewrite flow.
2. If resuming before the delivery receipt is terminal, finish exact-head CI verification and remove the temporary worktree only after success.
3. Follow up on pre-existing narrow desktop layout only as a separate requested change.

## Notes For Next Session
- Other character-merge work is active in the shared checkout; keep it out of this fix. Disposable isolated worktree: C:/Users/RondleLiu/.codex/worktrees/scene-annotation-ci/reNovel.
- Evidence root:.codex/acceptance-image/20261027-scene-flicker/. native-image-index.json lists22 final states; acceptance-receipt.json separates controlled reproduction and actual native reading smoke.
- Native resize API is ACL-denied. Sky system-menu resize observed11 px/arrow and1 px/Ctrl+arrow. Verify actual viewport. Native CDP surface capture avoids unrelated desktop occlusion.
- All temporary title-only DOM changes restored/reloaded. Desktop installed package remains open; emulator app may be stopped after receipt capture. Model/provider settings unchanged.
- watch-ci.py uses the configured Git credential helper for gh without printing credentials; inherited GITHUB_TOKEN is invalid. No subagents used.
