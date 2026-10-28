# Project Handoff

Last updated: 2026-10-29 00:30 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: in_progress

## Current Goal
Deliver0.2.4 to GitHub and Gitee: Android screen-off creation, hide skipped portrait events, and full-project scene classification totals.

## Current Position
Implementation, native acceptance, check:ci, release:check and signed packaging passed. Source commit/push, exact remote CI and dual publication remain. No implementation blocker. Windows production is installed; Android emulator has final speech-disabled UI build and original database restored at390x844.

## Recent Actions
- Added process-owned worker/workflow leases and separate Android dataSync foreground service/partial wake lock; preserve WebView scheduling only while active. Existing listening service unchanged.
- Added Android Settings background status/battery/notification entry points. Portrait lists/progress/events exclude skips while durable records remain.
- Compact current-revision category counts now cover every chapter. Pending chapters no longer count as kept-original; category loader supports direct/wrapped documents.
- Final production Windows/Android builds ran serially; production APK rebuilt after local emulator builds and retained speech. Final NSIS installed and reopened with correct results.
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

## Blockers / Risks
- Production arm64 ONNX cannot launch under this x86 emulator; documented emulator-ui path validates non-speech UI/integration. Physical-phone business/speech/upgrade testing remains user-owned.
- Android15+ dataSync quota, Doze and vendor power limits remain. Force-stop/reboot does not auto-resubmit paid requests; rewrite orchestration remains page-owned.
- A Windows firewall prompt from exited Rust tests remains untouched; installation succeeded through the installer keyboard controls. No network permission was granted. Earlier silent-install automatic review rejection was respected; visible native installer used.

## Next Steps
1. Commit accepted source/docs to main and push origin/main; await exact commit CI success.
2. Run release:publish -- .codex/acceptance-image/20261028-background-creation/acceptance-receipt.json --allow-android-ui-acceptance with NODE_USE_ENV_PROXY=1 if required; verify both public sources and installed update discovery.
3. Finish retention cleanup (preview kept current/management-spacing/scene-random-limit,8 obsolete files207087732 bytes), stop task mock helpers, record final URLs/CI and commit/push final docs.

## Notes For Next Session
- Toolchain: load .codex/toolchains/env.ps1, prepend node-v24.19.0-win-x64; CARGO_INCREMENTAL=0. No more native builds needed unless production source changes.
- Installed Windows path: .codex/acceptance-image/20261028-management-spacing/installed-windows. CDP9384, Android9385; use noDefaults:true. Windows final smoke helper fixture IDs are now cleaned; do not rerun fixture-dependent harnesses without reseeding.
- Native acceptance controllers must run serially per device; never trust stale uiautomator XML after null-root output. Use fresh dump paths and live installer state.
- Mock provider/update servers tracked in batch provider.pid/update-server.pid; accidental hidden installer PID56540 was created by this task at00:14 and is idle. Clean up only these verified task-owned processes; leave security UI untouched.
