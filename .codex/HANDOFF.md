# Project Handoff

Last updated: 2026-10-27 08:05 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: ready_for_review

## Current Goal
Add default-off project-library filters for characters without a primary portrait and scene images not inserted in body text; make library headings scroll normally.

## Current Position
Implementation `1d7310d` and installed native acceptance are complete; post-acceptance check:ci passed. Exact final pushed head, remote CI URL and terminal conclusion are recorded after push in `.codex/acceptance-image/20261027-asset-status/delivery.json`. User Android functional acceptance remains outstanding by project policy.

## Recent Actions
- Character filter excludes all portraits of a canonical character once it has a primary; merged identities and existing style/name/character filters compose.
- Scene filter uses current placement asset IDs, composes with chapter selection, and refreshes after insertion. Both filters reset pagination/scroll and default off when reopening the library.
- Removed sticky, shadow and glass heading overrides; titles remain in document flow.
- Serial desktop installer, Android release and release check passed; both fresh packages installed/launched.
- Windows smoke confirmed primary status transitions 34 -> 33 -> 0 and scene insertion 13 -> 12, plus restart persistence and default-off filters.
- 64 native screenshots cover both requested tabs, full size matrices, reduced Android text fields and four theme modes.

## Changed / Relevant Files
- apps/ui/src/illustrations/workspace.tsx: filters, empty states, page resets and current placement badges.
- apps/ui/src/illustrations/styles.css: checkbox row and nonsticky headings.
- apps/ui/test/project-asset-library-ui.test.mjs: four new rendered regressions, extended responsive checkbox coverage.
- apps/ui/public/workbench/illustrations.{js,css}: rebuilt tracked bundles.
- .codex/acceptance-image/20261027-asset-status/: ignored evidence, package copies and scripts.

## Validation
- Final targeted Chrome render run: 18 passed, 0 failed, 0 skipped.
- `npm.cmd run check:ci` passed: UI 302 passed / 115 optional browser tests skipped; skin 25 passed; Rust 480 passed / 1 ignored; lint/typecheck/contracts/server/UI build passed. Optional browser skips are not claimed as native acceptance.
- Accepted source hashes still match after all checks; no logic/UI change after native builds.
- acceptance-receipt.json indexes screenshots, actual physical/CSS viewport/DPR/safe-area metadata and accepted source hashes.
- packages/sha256.json records installer, portable, APK and installed EXE hashes.

## Blockers / Risks
- Windows requested 768x1024 clamps to actual CSS 944x1024; other four desktop sizes exact.
- Android used a task-owned emulator at DPR1 with 24px top/bottom safe areas. 320x280 is compressed viewport coverage, not an actual IME claim.
- Android functionality remains for the user's own test; project-side functional smoke was Windows only.
- Windows temporary project/model removed and original custom theme restored. Android original DB/WAL/SHM restored byte-for-byte with app ownership and SQLite integrity verified; temporary skin removed, dark theme and 390x844 restored, task emulator stopped.

## Next Steps
1. Read `delivery.json` for the exact pushed commit and terminal remote CI result.
2. User can install the preserved packages and perform Android functional acceptance.
3. No implementation follow-up is known; revert `1d7310d` if rollback is needed.

## Notes For Next Session
- Implementation commit: `1d7310d`; final documentation/push identity is in `delivery.json`.
- Evidence root: .codex/acceptance-image/20261027-asset-status/.
- Native Window closures must be rebuilt after process restart; old closures may still capture a stale Window after a new REPL variable declaration.
- NSIS SHA-256: `39752be255f665d0034c1c93edc0d9577a8e2c0dedb337660d37173dbf9f220a`.
- APK SHA-256: `58ac27961bc878bbf68bf14dbc4580ed2a1b380bff54340ebbf5ae44bac6144b`.
