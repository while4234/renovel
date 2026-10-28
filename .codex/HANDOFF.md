# Project Handoff

Last updated: 2026-10-28 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: published; physical-phone testing is user-owned

## Delivered
Free in-app updates are implemented and published as0.2.0. Settings offer auto (Gitee first), Gitee and GitHub. Source preference persists; automatic network fallback uses the exact same version/hash/signature; validation errors reject installation. Windows uses signed NSIS passive upgrade/restart; Android uses the existing PackageInstaller bridge and original signing identity. LITE packages retain models and application data.

Implementation commit32a0e0ca90938e1a5d6ec6c4ccf5266849fa5fc3 is on origin/main. Exact CI succeeded: https://github.com/while4234/renovel/actions/runs/40637463984 . Source-only predecessor6ad614b, offline-listening85ed5db/a3ab6df and maintenance9a9f2a7 are preserved. Final documentation commit/terminal CI are recorded in ignored delivery-final.json after push; no runtime source changed after acceptance.

## Public artifacts
- Stable GitHub: https://github.com/while4234/renovel-releases/releases/tag/v0.2.0
- Stable Gitee: https://gitee.com/RondleLiu/renovel-releases/releases/tag/v0.2.0
- Both repositories publish the same8 files: NSIS/signature, APK, Windows/Android manifests, notices, release notes and SHA256 list. Anonymous downloads of every file passed hash checks. Stable assets were not replaced during a successful resumed verification.
- Phone test start: https://github.com/while4234/renovel-releases/releases/tag/v0.1.1 . Renovel_0.1.1_phone-update-test.apk has the real speech runtime, original signer, code1001 and public sources; no local-test/emulator markers. Its anonymous APK hash passed. User can manually install once, choose GitHub, and upgrade to0.2.0. Devices already on0.2.0 must not downgrade/uninstall; wait for the next release instead. Preview is excluded from stable discovery.
- Gitee free limits:100MB/attachment and1GB total attachments/repo; about44MB per current stable version. No client token/server/domain required. Existing local release authorization works; do not ask user to log in again or print credentials.

## Validation
Evidence root: .codex/acceptance-image/20261028-app-update (ignored).
- Serial native builds passed. Windows installed0.1.1 -> signed0.2.0 -> automatic restart passed, chosen source retained and recoveredFromCrash=false. Fingerprints before/after match78 tables,3338 blobs,27 model files and2 listening files.
- Windows source functional smoke passed explicit choice, persisted choice, auto check/download fallback, preview filtering, unavailable/malformed metadata, downgrade, bad hash/signature, duplicate/busy operations and cancel/retry. sources-windows-functional.json; sources-windows-upgrade-result.json.
- Windows20 and Android21 native size/state captures: all five required sizes, long notes/progress/errors/ready/landscape controls; physical/CSS/DPR/safe-area recorded. Four theme modes reviewed on both native targets; original selections restored. Native UI assets match final JS/CSS. sources-native-image-index.json, sources-themes-index.json and sources-ui-equivalence.json.
- Production APK installs but reproduces known ONNX constructor SIGSEGV in emulator ARM translation. Speech-disabled native emulator-ui baseline boots; Gitee APK download/verification, system confirmation and cancel->ready passed. Restored390x844/dark. Actual phone business/speech/upgrade testing remains user-owned, now specifically via GitHub.
- Final check:ci passed: UI326/120 optional browser skips,skin26,Rust531/1 existing ignored/0failed,lint/typecheck/contracts/server/UI build. release:check/package passed; acceptance-receipt.json binds final sourceDigest and hashes with the explicitly authorized emulator-ui exception.
- Installed production source checks passed for Gitee, GitHub and auto. GitHub ordinary post-installer network checks timed out; relaunch with this machine's existing proxy environment passed. Gitee passed both runs. This is an observed network limitation, not authentication failure. No system proxy/security settings were changed. Public Node verification initially timed out, then succeeded using NODE_USE_ENV_PROXY=1 with the existing proxy environment. Do not promise all carrier routes work.

## Accepted SHA256
- NSIS: e14ed0c701db893f70eb03040ec4f2e0276fb38ffde07692be4e4e6943566f25
- Portable:3d6111624db7af3d1c45d13217b5e91f8a90a59ff85602ce97c1bb2d68e79ddb
- Production APK:4f9b845e8525c05a66339a5af726837454a403f5b11d1827d88b3492c0fb3708
- Android emulator-ui baseline:30b7d513615ade32d564dcce4abea9ae75f7e0ed7d67baae78d8b989e7a3a032; never distribute.
- Real phone test baseline:9d6e9350f8c0f6568e501ea775a49bc20ffc9932186dde553d470f26782ad942.
- Production packages are in evidence packages/; public allowlist/local-receipt.json is in artifacts/private/updates/0.2.0. delivery-sources.json records publication/source CI; phone-baseline-receipt.json records public preview verification.

## Cleanup and future operation
- Already deleted72 obsolete package/installation files,1,705,638,913bytes. Latest three batches retained: app-update,offline-listening,character-merge-token-limit. AGENTS.md records recurring delivery/low-space cleanup and the working native emulator UI command. Existing backups compressed by maintenance9a9f2a7 saved4.833GiB; preserve its recovery copies/notes.
- An additional deletion of3 superseded baseline packages inside the current batch was blocked by automatic approval review with only “blocked by policy”. No files were deleted by that attempt. Do not reroute/retry the denied deletion. Names/status are in cleanup-superseded-sources.json. D free space at checkpoint62,590,697,472bytes.
- Load .codex/toolchains/env.ps1 and prepend node-v24.19.0-win-x64. Native builds must be serial. CARGO_INCREMENTAL=0 for full tests. Publishing uses existing signing keys and authenticated CLI; ignore inherited invalid GitHub token variables in network children as implemented.
- Future release: prepare version/notes, build Windows then Android LITE, installed acceptance, check:ci/release:check/package, commit/push/exact CI, gated release:publish with receipt. Never overwrite a stable package; fixes require a higher version.
- Final cleanup receipt runtime-cleanup.json records whether local acceptance servers and debug sessions were stopped. Android emulator remains available at390x844. Do not retry the production speech crash; use build:android:ui-acceptance for non-speech native acceptance.
