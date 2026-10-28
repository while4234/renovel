# Project Handoff

Last updated: 2026-10-28 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: in_progress

## Goal and current position
Deliver in-app updates with selectable free Gitee and GitHub sources. User owns physical-phone business/speech/upgrade testing and will use GitHub. No further account login is needed. The local Gitee publishing credential was saved and authenticated; never print it or put it into the client/Git.

Single-source implementation 6ad614b3ea1adc6cf57b82274fae152f56110685 is pushed; exact CI passed https://github.com/while4234/renovel/actions/runs/40629603705. Multi-source changes are implemented but uncommitted. Preserve offline-listening commits85ed5db/a3ab6df and concurrent maintenance9a9f2a7.

## Implemented
- Native source preference auto/Gitee/GitHub, persisted across restart. Auto checks Gitee first and falls back to GitHub. Network download failure retries the same immutable version/hash/signature from its declared mirror; integrity failure never falls back. Manual sources stay fixed. Strict official HTTPS repositories/redirect allowlists and operation guards remain.
- Shared settings source selector and actual-source label, responsive layouts. Frontend cannot supply arbitrary URLs or installation paths.
- Identical dual-source manifests and publication tooling. GitHub authenticated draft lookup is by list/ID, not the unpublished tag endpoint. Gitee uploads as preview, verifies every anonymous attachment, then marks stable. Stable files are immutable; interrupted two-site publishing can be resumed.
- Gitee public repo RondleLiu/renovel-releases, default master. Preview v0.2.0 ID1248263 currently has only THIRD_PARTY_NOTICES.txt. Its authenticated upload and anonymous download/hash passed. Official free quota100MB per attachment/1GB repo; packages total about44MB/version. User did not request a third-party proxy.
- GitHub public repo while4234/renovel-releases has draft v0.2.0 ID426252411 with OLD assets. No stable release has been published. Replace draft assets using the gated publisher after final checks/commit/CI.

## Current acceptance
Evidence root: .codex/acceptance-image/20261028-app-update (ignored).
- Four serial builds finished: Windows0.1.1 isolated-source baseline, Android0.1.1 emulator-ui isolated baseline, production Windows0.2.0 LITE, production Android0.2.0 LITE.
- Windows source-selection functional smoke passed: source persistence, explicit source, automatic check/download fallback, preview filtering, unavailable/malformed metadata, downgrade, corrupted hash/signature, cancellation, duplicate/busy operations. sources-windows-functional.json.
- Signed Windows0.1.1 ->0.2.0 upgrade/restart passed with source preference retained and recoveredFromCrash=false. sources-windows-upgrade-result.json. sources-persistence-before/after.json are identical across78 tables,3338 blobs,27 model files,2 listening files.
- Windows20 native screenshots, five actual sizes x available/error/downloading/ready; metrics no horizontal/content overflow. Android21 native adb screenshots including all five sizes/long notes/progress/error/landscape install controls, restored390x844. Representative captures at every size visually reviewed.
- Android source Gitee downloaded/verified the real production APK and reached system installation confirmation; cancel -> ready passed. android-sources-system-installer.png and android-sources-install-cancel.json. Production APK installed/launched once and reproduced the known ONNX startup SIGSEGV; android-sources-production-crash.log. UI baseline restored and preference retained.
- Current hashes: NSIS e14ed0c701db893f70eb03040ec4f2e0276fb38ffde07692be4e4e6943566f25; portable 3d6111624db7af3d1c45d13217b5e91f8a90a59ff85602ce97c1bb2d68e79ddb; production APK4f9b845e8525c05a66339a5af726837454a403f5b11d1827d88b3492c0fb3708. UI baseline APK30b7d513615ade32d564dcce4abea9ae75f7e0ed7d67baae78d8b989e7a3a032. Final packages preserved in packages/.
- Final check:ci/release:check/release:package passed: UI326/120 optional skips,skin26,Rust531/1 ignored/0failed. acceptance-receipt.json now binds final sourceDigest and package hashes.

## Active work / next steps
1. Phone baseline0.1.1 finished and verified: real runtime/public sources, code1001/existing signer/no test markers, SHA2569d6e9350f8c0f6568e501ea775a49bc20ffc9932186dde553d470f26782ad942. Accepted production0.2.0 APK restored. Publish this separate phone baseline only as preview; do not distribute emulator-ui APKs.
2. Final local gates and acceptance receipt are complete. Commit all intended changes, push, then wait for the exact remote CI before formal publication.
3. Update GIT_NOTES, commit intended files and push origin/main; wait for that exact SHA CI success. Then release:publish with --allow-android-ui-acceptance. Verify anonymous manifest/package downloads at both sites and installed production source checks.
4. Give user production0.2.0 APK and optional real0.1.1 phone baseline; clearly distinguish phone tests still pending. Update handoff/delivery receipts, run dev-finish, final Git status.

## Operational notes
- Load .codex/toolchains/env.ps1 and prepend node-v24.19.0-win-x64. CARGO_INCREMENTAL=0 for full tests. All native builds must remain serial.
- Windows installed production under evidence installed-windows; CDP9384. Android emulator5556 UI0.1.1, CDP9385 needs forward refresh after restart. Test servers8796/8797 (Android adb reverse8796->8797) use scenario.json; avoid conflicting scenarios.
- CLI GitHub keyring works; remove inherited invalid GITHUB_TOKEN/GH_TOKEN only in network child processes. Gitee helper decrypts locally and omits credential/response bodies in errors. PowerShell child helper removes inherited PSModulePath and trims encrypted text.
- Production Android crashes in ARM translation before UI; documented emulator-ui command removes speech links, release checks reject marker. Do not retry emulator speech or require a phone connection. User-owned phone testing remains outstanding.
- Cleanup already deleted72 obsolete package/install files,1,705,638,913bytes. Latest three batches retained: app-update,offline-listening,character-merge-token-limit; screenshots/logs/receipts retained. AGENTS has end-delivery/low-space maintenance rule. About62.7GB free on D now. Concurrent maintenance9a9f2a7 compressed48 backups and saved4.833GiB; preserve its notes/recovery copies.
