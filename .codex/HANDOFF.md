# Project Handoff

Last updated: 2026-10-27 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: ready_for_review

## Current Goal
Fix Web prompt scrolling and similar desktop/Android management-page constraints; deliver accepted source to origin/main.

## Current Position
Implementation and local acceptance are complete. Source commits: 9741322 and e5402d9. Final delivery commit, exact-head CI URL and terminal conclusion are recorded in the ignored `.codex/acceptance-image/20261027-prompt-scroll/delivery.json` after push; consult that receipt for publication status.

## Recent Actions
- Default template/model settings use initially collapsed disclosures, preserving unsaved selections.
- Management pages and active prompt panes scroll naturally; narrow rewrite columns stack and all tabs fit 320px.
- Corrected Arco template-dialog height constraints after installed Android acceptance exposed clipped actions.
- Both final native packages installed/launched; Windows edit/save/restart persistence passed.
- Completed 72 indexed native screenshots: 27 Windows, 45 Android, including all requested sizes, four themes, defaults/tabs/last rule/model details and real Android IME.
- Full CI gate passed after synchronizing stale route test expectations with the new entry cache version. No production changes after native builds.
- Removed only task-created templates/models, verified other catalogue IDs unchanged/no dangling defaults, restored themes/Android size, closed acceptance window and stopped emulator.

## Changed / Relevant Files
- `apps/ui/public/workbench/management.css`, `bridge.js`: scroll layout and disclosures.
- `apps/ui/public/workbench/index.html`, `apps/ui/src/workbench-entry.ts`: entry/style version 20261027-scroll.
- `apps/ui/test/management-scroll-ui.test.mjs`, `template-catalog-refresh.test.mjs`, `skin.test.mjs`, `apps/ui/package.json`: production-bundle regressions and exact route expectations.
- `GIT_NOTES.md`: acceptance, hashes and rollback notes.
- `.codex/acceptance-image/20261027-prompt-scroll/`: ignored receipts, screenshots, logs and preserved packages.

## Validation
- Serial Windows installer build, Android arm64 release build, strict release check: passed.
- Installed Windows functional smoke: native edit/save, close/restart, persisted content confirmed (`windows-save.json`, `windows-restart.json`).
- Final targeted Chrome regressions: 10 passed, 0 skipped, 0 failed across 12 viewports.
- `npm.cmd run check:ci`: passed; lint/typecheck/contracts, UI 302 passed / 118 optional browser tests skipped, skin 25 passed, Rust 480 passed / 1 ignored, server/UI build.
- Native acceptance is recorded separately from skipped optional browser tests in `acceptance-receipt.json`.
- Portable SHA-256: 36e5f8feee9df807bffa385360f456482e84cf24870d71da44706543941f8153.
- NSIS SHA-256: a3440e98ab6d8af796c8220be350b03af49b6162199546527386fac0d5d836e9.
- APK SHA-256: 93131b434c455855bb72636e091b07adb1ffd27d72db371f3923b5975186f2a2.

## Blockers / Risks
- No known implementation blocker. Remote publication status is in `delivery.json`.
- Windows requested 768px width clamps to CSS 944px; other requested desktop sizes are exact.
- Android layout acceptance used a task-owned emulator, DPR 1 and 24px top/bottom safe areas. Android functional acceptance remains user-owned.
- Other computer's Web deployment still needs the accepted code/assets and a service restart/cache refresh.

## Next Steps
1. Check `delivery.json` for final pushed SHA and terminal CI result.
2. Update/rebuild/restart the Web deployment on the other computer, then refresh the page.
3. User performs any desired Android functional acceptance on their own device.

## Notes For Next Session
- Explicit installer destination avoids stale virtualized LOCALAPPDATA installs; validate embedded entry/style version.
- Native helper scripts/evidence remain ignored. No fixture or provider credential is committed.
- Android default 390x844/density 160 restored before emulator shutdown. Existing custom skins were preserved.
- Roll back implementation with `git revert e5402d9 9741322`; no schema migration.
