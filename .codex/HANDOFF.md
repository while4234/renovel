# Project Handoff

Last updated: 2026-10-30 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: ready_to_publish_before_ci

## Current Goal
Deliver 1.0.4 with downloadable MeloTTS. User explicitly prioritized publication before cleanup.

## Current Position
Implementation, both signed production builds, installed acceptance, complete check:ci, release:check and release:package passed. User now authorizes publishing first. Runtime acceptance remains valid; release-tooling changes passed9targeted tests and require full/remote checks after publication.


- User instruction2026-10-30: publish both packages first, then finish pending full/remote CI. AGENTS and docs updated; --publish-before-ci added, known failures still rejected.9release-tooling tests passed. Native app code and signed artifacts unchanged; acceptance checkCi is truthfully pending for the final tooling revision.

## Changes
- Added official vits-melo-tts-zh_en: one female voice, runtime speaker0/original ZH, MIT,44.1kHz. Archive167006755bytes; SHA256e58351ed7149f290a54534538badd4077cdbe6fddc964b24d0bee870415d1514; reserve200000000bytes. Chinese plus English words in included lexicon.
- VITS loader supplies catalogued dict/. Original three models/default selection remain. UI renders catalogue descriptions/tags;320x280voice-note input now fully scrolls into view. Model weights excluded from installers.
- Relevant files: contracts/tts-catalog.json; crates/listening/src/{synthesis,catalog,session}.rs; apps/ui/src/listening/{models,voices,styles}; generated listening assets, tests, licenses, version manifests and listening/release docs.

## Validation / Artifacts
- Evidence: .codex/acceptance-image/20261030-v1.0.4-melotts.
- Windows actual native download/cancel/retry/install, preview, six narration segments, repair, upgrade and restart passed.12projects/19providers retained. Original3listeningJSONfiles restored byte-identically; new Melo remains installed, no autoplay.
- Windows41screenshots:5sizes x4themes x2screens plus320x280note. Actual installed WebView2 controller bounds inside maximized2560x1392 host, not OS-window resizing. Note44/44px visible.
- Android UI-only42screenshots:5sizes x4themes x2screens, real absent card and320x280note. Voice chooser uses a read-only ready-state response fixture; no Android model download/speech claim. Restored390x844; note44/44px visible.
- check:ci passed: UI345/130optional browser skips, skin26, Rust554/1existing ignored,0failed. release:check/package passed. acceptance-receipt.json binds source and production hashes.
- NSIS d52803c81bc83f47d8c084d2cd1411e84a3a41c618247e67be75e795437753dd; APK856538fcf9f1d87eaaddf4c9d2960fc5de4c73f54e95bdf143ac938504156d35. Portabled056bfb289228eed140d74828348dee962ad5a126d14c53131bfe5def963df1e matches installed binary except expected Tauri UNK-to-NSS marker.
- SourceDigest f8396cc7186b279333f36b07eea437febd7c8c1cb0f2c01f125423b1fef6d100.
- UI-onlyAPK1902185ec46c738ac488b85fcd2c0e74cd2a67c37f6949dd387754d7868d101e is never distributable. Production APK retains speech runtime, version1.0.4/code1000004.

## Limits / Cleanup
- Known production ONNX ARM translation failure on x86 emulator; physical-phone speech/performance/background/upgrade remain user-owned.
- First check:ci failed at Rust archive creation due disk space, not test assertions. Scoped NTFS compression retained20.6GB logical incremental files in10.3GB and recovered10.1GB physical space; complete gate subsequently passed.
- User then requested deleting unused files instead of compression, and most recently requested publishing first. Automatic review rejected cache and reviewed old-package deletion with only blocked by policy; nothing was deleted. See cleanup-blocked.json, compiler-cache-compression.json and retention-plan.json. Cleanup is deferred, not a release blocker.
- Keep1.0.4/1.0.3/1.0.2 distribution batches and protect the registered active Windows installation in20261029-v1.0.1-image-recovery/installed-windows. Do not blindly apply default cleanup ordering: updated installed binaries make the old-named batch look recent. Keep4 preview had0candidates; reviewed obsolete top-level1.0.1backups total72967260bytes remain.

## Next Steps
1. Commit/push final release-tooling changes, then immediately publish both sources using --publish-before-ci; do not wait for CI.
2. Run verify-published.mjs, then complete full check:ci and final exact-commit CI after publication; record actual outcomes.
3. Update final GIT_NOTES/HANDOFF, commit/push docs and wait exact docs CI. Run dev-finish.
4. Close owned debug port9384 and ADB9385forward; reopen Windows normally. Restore original listening state already complete.

## Notes
- No subagents. SourceDigest excludes documentation; final docs checkpoint does not require native rebuild.
- Native UI-only fixture is restored after each test. Evidence/weights/user-data backups stay ignored.
