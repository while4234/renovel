# Project Handoff

Last updated: 2026-10-29 00:55 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
Deliver0.2.4 to GitHub and Gitee: Android screen-off creation, hide skipped portrait events, and full-project scene classification totals.

## Current Position
0.2.4 is published and anonymously verified on GitHub and Gitee. Source commit bd1e2683fdc0cd04f61648db5576ba8cfadf7b90 passed exact CI. Windows production is installed; Android emulator has final speech-disabled UI build and original database restored at390x844. Final documentation commit/CI is recorded in ignored delivery-final.json; runtime source is unchanged.

## Recent Actions
- Added process-owned worker/workflow leases and separate Android dataSync foreground service/partial wake lock; preserve WebView scheduling only while active. Existing listening service unchanged.
- Added Android Settings background status/battery/notification entry points. Portrait lists/progress/events exclude skips while durable records remain.
- Compact current-revision category counts now cover every chapter. Pending chapters no longer count as kept-original; category loader supports direct/wrapped documents.
- Final production Windows/Android builds ran serially; production APK rebuilt after local emulator builds and retained speech. Final NSIS installed and reopened with correct results.
- Published both stable sources; all8 files per source passed anonymous SHA256 checks. Installed Windows Gitee/GitHub/auto checks passed and original source preference was restored.
- Removed own Windows fixture/model/template records and dummy credentials.77/78 database tables match original exactly; sync_meta logical metadata advanced during fixture operations. All3340 original blobs,27 model files and2 listening files match. Android original DB/WAL/SHM restored with hash verification.

## Changed / Relevant Files
- apps/server/src/background_work.rs and native mobile bridge CreationService.kt: activity/service lifecycle.
- apps/ui/src/background-creation.ts, workbench-bridge.ts and public/workbench/background-creation.js: workflow lease and settings.
- apps/ui/src/illustrations/{batch-progress.ts,character-batch-generation.tsx,background-jobs.tsx}: display only generated items.
- crates/storage/src/lib.rs, apps/server/src/lib.rs, identification-statistics.js and patch-legacy-progress.mjs: full-project counts.
- docs/platform/android.md; docs/release/0.2.4.md; version/lock files; GIT_NOTES.md.
- Evidence: .codex/acceptance-image/20261028-background-creation; acceptance-receipt.json is ready for release:publish.

## Validation
- check:ci passed: UI335/461 passed,126 optional browser skips; skin26; Rust533 passed/1 existing ignored/0failed; lint/typecheck/contracts/server+UI build.
- Explicit relevant browser/helper regressions20/20 passed,0skips. Earlier61 targeted workflow tests passed; workspace compact-count route test1/1 passed.
- Installed Windows: full five-size portrait/statistics matrix and four themes; final production9/9 portraits with75 skips hidden,21 scenes, restart persistence. Upgrade0.2.3->0.2.4 preserved original data.
- Android installed emulator UI: full five-size portraits/statistics/settings matrix and four themes. Physical PNG dimensions asserted against measured viewport/DPR; safe-area recorded.121.7s screen-off:9 portraits generated and8 sequential JS/native callbacks. Concurrent leases,20 rapid stop/start cycles, resource release and settings entries passed.
- Final production APK signature/hash validated through older local baseline, system installer confirmation opened, cancel returned ready. Test-source baseline and speech-disabled builds are excluded from publication.
- release:check and release:package passed; current release server rebuilt. artifacts/private/updates/0.2.4/local-receipt.json sourceDigest ae7b233b61c4f55eaf4dbb0b2d8559892a25359a8c2aeb634515a04a63368d40.
- Production NSIS c6c9e05bb65eedb41dbaf5ca5e403a765a8d1d4178bd7557300cce1b6d7abdbe; APK38e584d18820fa52aae57a9f1db72dcc0c165cd41f1b90a6da8f9f60ad733a7a.
- Local UI APK af3c6e0f2a0257e2e4f365413253dac68ef7e203788e2b86fda6718dd5b6e0ed. Native production EXE differs from portable only at standard Tauri UNK->NSS bundle marker.

- Source CI: https://github.com/while4234/renovel/actions/runs/40727434271 -> success.
- GitHub: https://github.com/while4234/renovel-releases/releases/tag/v0.2.4
- Gitee: https://gitee.com/RondleLiu/renovel-releases/releases (stable tag v0.2.4, release1251021). The index is the verified web release page; tag routes redirect to source archives.
- Cleanup retained20261028-background-creation,20261028-management-spacing,20261028-scene-random-limit. Removed8 obsolete0.2.1 package files, reclaimed207087732 bytes; free D32179216384 bytes. Task mock servers/idle hidden installer stopped.

## Blockers / Risks
- Production arm64 ONNX cannot launch under this x86 emulator; documented emulator-ui path validates non-speech UI/integration. Physical-phone business/speech/upgrade testing remains user-owned.
- Android15+ dataSync quota, Doze and vendor power limits remain. Force-stop/reboot does not auto-resubmit paid requests; rewrite orchestration remains page-owned.
- A Windows firewall prompt from exited Rust tests remains untouched; installation succeeded through the installer keyboard controls. No network permission was granted. Earlier silent-install automatic review rejection was respected; visible native installer used.

## Next Steps
1. User updates the phone through Settings -> App update and tests long screen-off creation/business workflows and speech on the physical phone.
2. For long background work, use Settings -> screen-off creation to review battery optimization and notification state; Android system limits remain.
3. Final documentation commit CI is monitored before the response; its exact URL/conclusion are saved in delivery-final.json without another runtime change.

## Notes For Next Session
- Toolchain: load .codex/toolchains/env.ps1, prepend node-v24.19.0-win-x64; CARGO_INCREMENTAL=0. No more native builds needed unless production source changes.
- Installed Windows path: .codex/acceptance-image/20261028-management-spacing/installed-windows. CDP9384, Android9385; use noDefaults:true. Windows final smoke helper fixture IDs are now cleaned; do not rerun fixture-dependent harnesses without reseeding.
- Native acceptance controllers must run serially per device; never trust stale uiautomator XML after null-root output. Use fresh dump paths and live installer state.
- publication-receipt.json, retention-cleanup.json and delivery-final.json hold final delivery metadata. Mock services and the accidental hidden installer have been stopped. Leave the unrelated firewall permission unchanged.
