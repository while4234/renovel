# Project Handoff

Last updated: 2026-10-28 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: in_progress

## Current Goal
Deliver the approved free GitHub Releases in-app updater, the Android emulator UI workaround, and retention of only the latest three acceptance-package batches.

## Current Position
Version 0.2.0 updater is implemented and both production LITE targets have been rebuilt serially. Installed Windows 0.1.1 -> signed production 0.2.0 upgrade/restart passed twice. Emulator speech-disabled UI build now boots and native layout/install-entry checks passed. Final check:ci, release server build, release:check and release:package passed. No updater commit/push or public Release yet. Source base includes offline-listening commits 85ed5db/a3ab6df and concurrent maintenance commit 9a9f2a7; preserve them.

## Recent Actions
- Added signed Windows updater, Android PackageInstaller, strict immutable manifests, native download/hash/cancel/single-operation guard, task/data checkpoint, daily check and common settings card. Release scripts verify version/signature/APK identity, source and acceptance hashes, exact CI, draft assets and public downloads.
- Fixed updater exit callback to mark the native lifecycle clean; final restart reports recoveredFromCrash=false.
- Implemented opt-in emulator-ui feature and build:android:ui-acceptance. It removes Android sherpa references/DT_NEEDED, preserves UI/native bridge/signing identity, and carries a release-rejected marker. Production still loads the real speech runtime. AGENTS.md documents this and fallback boundaries.
- Native Android UI: all five requested sizes, available/downloading/ready/error states, long notes and landscape install controls. Actual wm sizes and DPR1, CSS viewport and safe-area recorded. Settings permission, PackageInstaller confirmation, cancellation -> ready, retry and UI-only 0.1.1 -> 0.2.0 install/reopen passed. Phone business/speech testing remains user-owned.
- Retention script preview/apply passed: removed 72 obsolete package/installation files (1,705,638,913 bytes). Retained app-update, offline-listening and character-merge-token-limit batches; screenshots/logs/receipts retained. Free space after cleanup 61,175,857,152 bytes (concurrent builds affect later free space). No user data/keys/models removed.

## Relevant Files
- apps/native/src-tauri/src/updates; Android UpdateInstaller.kt; crates/storage/src/app_updates.rs.
- apps/ui/public/workbench/app-update.* and settings/bridge/frontend integration.
- scripts/update-release-*.mjs, native-build.mjs/android-build.mjs/listening-package.mjs; scripts/acceptance-cleanup.ps1.
- crates/listening/src/synthesis.rs emulator gate; AGENTS.md and docs/app-updates.md.

## Validation / Artifacts
Evidence root: .codex/acceptance-image/20261028-app-update (ignored).
- Production Windows NSIS SHA256: 703183190d48c40eb9b2c8aeb445193b8e8628b6cdc41b2b274ce3e178f51025; 15,666,970 bytes.
- Production portable SHA256: 2bafcdd72d3e2c85adcd6dacea9d7d1341c1b14f27e44e9003e89fbdf6db5983.
- Production Android APK SHA256: cfaf68d33d6a1e8671a9b8f793a83030595ba2aec74422a3b29a5772e9c3baf2; 28,329,840 bytes. Version0.2.0/code2000, existing signer, license assets present.
- Windows: real native-window five-size matrix (test config lowers the old minimum and grants set-size); final production upgrade has same UI and default production permissions. Network/invalid manifest/downgrade/signature/hash/duplicate/cancel/retry checked. final-persistence-before/after match across78 tables,3338 blobs,27 model files,2 listening files.
- Final production APK installs but reproduces ONNX constructor SIGSEGV in emulator; android-production-crash.log. Restored UI-only APK for future emulator use, default390x844. UI acceptance APK SHA2560c352298486f63c483d053ca488101a47549ced8306248c5617c937c91fb01f3; baseline0.1.1 separately preserved.
- Final check:ci passed UI324/120optional browser skips,skin26,Rust526/1ignored/0failed, lint/typecheck/contracts/server/UI build. Installed UI hashes match final UI. Logs: check-ci-delivery.log, release-check-delivery.log, release-package-delivery.log.
- Final release:check/package passed. acceptance-receipt.json binds final source/package hashes and explicitly records the emulator-ui exception. Commit/push/remote CI and publication remain.

## Next Steps
1. Commit the intended final source/docs/rules after staging review; push main and inspect exact CI terminal.
2. Use the completed exact acceptance receipt with androidNative=blocked, androidLayout=passed, method=emulator-ui-build, authorized=true and hashed androidUiBuild {artifact,sha256,speechDisabled:true,installEntry:passed}. Publish with --allow-android-ui-acceptance; NEVER distribute the UI-only APK.
3. Update GIT_NOTES/HANDOFF, commit intended files, push main without force, wait for exact pushed CI success. Public while4234/renovel-releases is initialized; publish0.2.0 and verify anonymous hashes/latest endpoints and production native check.
4. Final docs checkpoint and CI if needed; dev-finish and concise delivery.

## Operational Notes
- Load .codex/toolchains/env.ps1 and prepend node-v24.19.0-win-x64. Use CARGO_INCREMENTAL=0 for full local tests. Native builds are serial (shared UI dist).
- Windows final app installed under this run's installed-windows, CDP9384. Emulator5556 runs UI-only0.2.0, CDP forwarding must refresh after process restart. Test servers localhost8796(Windows) and8797(Android via adb reverse8796) are local only; PID files in evidence directory.
- CLI GitHub keyring login works. Clear inherited invalid GITHUB_TOKEN/GH_TOKEN only in network child processes. No need to log in again. Never regenerate signing keys.
- Concurrent maintenance9a9f2a7 compressed48 old backup database/WAL files, preserving hashes and reclaiming4.833GiB; its broad deletion was blocked. Separate targeted installer retention in this task succeeded. See docs/maintenance/disk-cleanup-2026-10-28.md. Preserve its notes and protected recovery copies.
