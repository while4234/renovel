# Project Handoff

Last updated: 2026-10-30 Asia/Shanghai
Project root: C:/Users/RondleLiu/.codex/worktrees/web-parity-publish/reNovel
Branch: codex/web-parity-publish
Status: deployed; local/visual acceptance passed, exact-commit remote CI receipt tracked separately

## Current Goal
Make the Web task/progress panel, command notices and warning/failure states readable in day, night, system and custom glass themes. Keep native UI and user configuration intact.

## Current Position
- Deployed https://renovel.top with index-DU2xlDdS.js. Only the hashed entry and index.html changed; old assets are retained. API was not restarted, and no project task was started/stopped.
- Undefined --bg-secondary caused a dark fallback behind day-mode dark text (contrast 1.01:1). The Web-only component now uses shared surface/text/border/shadow tokens; failure/warning accents use semantic markers and borders with readable primary text.
- Custom panels/notices use a single 72% tinted background, 5px blur and edge highlight. No shared skin runtime, native CSS, retry behavior or native package changed.
- Full local check:ci and explicit Chrome regression passed. Source push/exact remote CI terminal status is recorded in ignored theme-final.json and theme-ci.json, avoiding a documentation-only CI loop.
- Windows/Android 1.0.5 remain delivered on GitHub/Gitee. This guarded Web-only correction uses the documented native-build exception; it does not claim new native acceptance.

## Recent Actions
- Fixed panel and notice theme tokens; retained existing task observation, feedback and retry behavior.
- Real Chrome regression switches light/dark/system and custom light/dark, covering failure details, stale connection warnings, command state/toast and return from glass to day.
- Actual authenticated HTTPS previews: 16 accepted screenshots (4 modes x 390x844,320x740,844x390,1280x800), no horizontal overflow, minimum task contrast 6.48:1 including black/white wallpaper bounds. Glass screenshots include visible synthetic bright/dark stripes and blur.
- Automatic review rejected uploading/saving test skins due to possible persistent configuration changes. Accepted safer validation used production applySelection only in page memory, with no settings UI/save/upload; reload restored the original mode.
- Test-only browsers closed. No configuration import, model generation or project writes. Task data was only observed; the project currently shows 19 published chapters from the user's own processing.
- AGENTS.md now explicitly requires shared theme tokens and contrast checks for Web-injected panels, notices and errors.

## Changed / Relevant Files
- apps/ui/src/web-task-status.ts: Web-only panel/notice CSS and notice class.
- apps/ui/test/web-parity-ui.test.mjs: real computed contrast/glass/theme-switch regression.
- AGENTS.md; docs/deployment/web-loading.md; docs/release/SUPPORT_MATRIX.md; GIT_NOTES.md.
- Evidence: D:/workspace/reNovel/.codex/acceptance-image/20261030-web-task-themes/.
- Deployment rollback: ignored .codex/web-deployment/rollback-task-themes-* retains the old HTML; old entry script remains served.

## Validation
- npm.cmd run check:ci passed: UI376 passed/135 optional skips; skin26; Rust559 passed/2 ignored; lint/typecheck/contracts/build passed.
- Explicit real Chrome observer regression passed; theme-before.log reproduces contrast1.01, theme-after.log confirms the correction. Optional skipped browser tests are not claimed as passing.
- Actual HTTPS visual receipts: deployed-receipt.json (matrix, initial reload locator assumption failed); reload-receipt.json corrects navigation; glass-receipt.json confirms visible wallpaper, 8 custom screenshots and reload. theme-final.json selects the final 16 accepted screenshots.
- UI index SHA256 e9b4906c3ddd2daeabffda6c4b757a7a3adcfddf976827deef6d96e74c89898f; entry SHA256 06f1a55d46aa45f8f104f8fefbb87735bd0950479ebaa091a382a2d4a96ccd49.
- API binary unchanged: SHA256 1c6cdb1546992a187c32df9851aa6682a2bcdc762ba1391d9cdf4490c442e539.
- Previous retry source bd90a37 CI41024477891 and docs ba6c165 CI41025441020 passed.

## Blockers / Risks
- Public save/upload skin testing was replaced by nonpersistent preview after automatic rejection; no new saved-skin persistence result is claimed. Physical iOS/Safari visual acceptance remains user-owned.
- Earlier authorized one-scene generation test returned HTTP502. This appearance task makes no model calls and does not re-diagnose that historical result.
- Browser-owned rewrite coordination still requires the originating browser to stay open; no scheduler behavior changed.

## Next Steps
1. Read theme-final.json/theme-ci.json for exact pushed commit and terminal CI. If pending, follow that exact run; code/deployment and local acceptance are complete.
2. User can refresh the Web page when convenient to load the new entry. Do not trigger processing or repeat configuration import as part of a theme check.

## Notes For Next Session
- Original checkout D:/workspace/reNovel holds toolchains/deployment and private ancestor 0f0c58a. Never push that main ancestry. Public commits use this isolated worktree.
- Load original .codex/toolchains/env.ps1 for local checks. Do not rebuild native packages for this unchanged native behavior.
- Latest native batches remain 1.0.5/1.0.4/1.0.3 with the older-named active installation protected; this Web-only batch adds no native packages or cleanup candidates.
