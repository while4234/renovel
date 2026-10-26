# Project Handoff

Last updated: 2026-10-26 23:43 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
Improve project asset library pagination, portrait style filtering and occurrence ordering, and preserve the library when inserting a scene illustration.

## Current Position
- Implementation commit: `06904e8` (`fix: improve project asset library browsing`). All four requested changes are implemented and accepted on the installed Windows package; both native packages passed layout acceptance.
- Exact pushed SHA, CI URL and terminal conclusion are recorded after push in `.codex/acceptance-image/20261026-asset-library/delivery.json` and reported in the final reply. This separate local receipt avoids self-referential commit hashes in tracked documentation.
- No logic or UI changes were made after the final native builds and installed acceptance.

## Recent Actions
- Pagination scrolls only the project library content to the top; filter changes restart at page 1.
- Portraits support All/真人/3D/日漫/韩漫, compose with character/name filters, resolve merged identities and sort/group by occurrence before pagination. Unknown styles remain in All.
- Scene insertion keeps the library mounted but hidden/inert; confirmation, cancellation and errors retain page/chapter/scroll. Reader DOM order preserves the existing modal focus behavior.
- Native short-height checks led to full-height overlay usage, nonsticky library headings and unsplit tab counts.
- Windows final-package insertion retained page 2/3 and scrollTop 167; badges updated. Earlier inserted placement survived reinstall/restart. Four style totals and six-page character grouping were checked.
- Temporary Windows project/model removed. Android original database restored byte-for-byte and integrity checked; original themes and Android 390x844 restored; task emulator stopped.

## Changed / Relevant Files
- `apps/ui/src/illustrations/workspace.tsx`: library filters, ordering, scrollport and retained insertion state.
- `apps/ui/src/illustrations/components.tsx`: page-change notification and filtered empty state.
- `apps/ui/src/illustrations/styles.css`: portrait filters and compact layout.
- `apps/ui/test/project-asset-library-ui.test.mjs`, `apps/ui/package.json`: seven new rendered regression cases in the unit suite.
- `apps/ui/public/workbench/illustrations.{js,css}`: rebuilt tracked bundles.
- `GIT_NOTES.md`: validation, package hashes and rollback.

## Validation
- Final serial `build:desktop:installer`, `build:android:release`, `release:check` passed; both artifacts installed and launched.
- Focused Chrome-rendered tests: 14 passed, 0 skipped, 0 failed (new library cases plus deletion/navigation).
- Full `npm.cmd run check:ci` after native acceptance passed: UI 302 passed/111 optional browser tests skipped; skin 25 passed; Rust 480 passed/1 ignored; lint, typecheck, contracts and server/UI build passed. Skipped tests are not claimed as native acceptance.
- 74 native screenshots and per-screen physical/CSS/DPR/safe-area metadata are indexed by `.codex/acceptance-image/20261026-asset-library/acceptance-receipt.json`; all inspected library scrollports had no horizontal overflow.
- All three asset tabs covered the full desktop and Android matrices, including compressed Android 320x280; both targets checked dark/light/system/custom themes.
- Logs: `targeted-tests.log`, `check-ci-final.log`, `build-desktop-final.log`, `build-android-final.log`, `release-check-final.log` under the same ignored evidence root.

## Blockers / Risks
- No implementation blocker. Android functionality remains user-owned; project-side native functional smoke was performed on Windows.
- Windows minimum CSS width is 944: requested 768x1024 was checked at actual 944x1024 (physical 946x1026); the other four desktop sizes matched exactly.
- Android used a task-owned emulator with DPR 1 and 24px top/bottom safe areas. The 320x280 case simulates compressed height, not automated IME interaction.

## Next Steps
1. User can install the preserved APK/installer and perform Android functional acceptance.
2. Read `delivery.json` for the exact pushed head and CI result; no implementation follow-up is known.

## Notes For Next Session
- Evidence and preserved packages: `.codex/acceptance-image/20261026-asset-library/`; `packages/sha256.json` holds all hashes.
- NSIS SHA-256: `dd214ca14bb22e63ce8e9d2e06c20c77d7b1d8ab9aba25e7548fe0651f55b61f`.
- APK SHA-256: `9ef34df8de4071c375525300d899de3dba19872f89f61f4d46f340091f37f9aa`.
- Native Windows control used node_repl + sky. Resizing requires short waits after opening the system menu and selecting Size; first Right/Down selects the corresponding edge. Refresh native state after resizing before coordinate input.
- Android SQLite fixture transfer must checkpoint WAL before copying the main database. Original backup restoration is verified in `cleanup-receipt.json`.
