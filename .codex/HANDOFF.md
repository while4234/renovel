# Project Handoff

Last updated: 2026-10-29 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: delivered

## Current Goal
Deliver RENovel 1.0.0 with target-only rewrite evidence, batch illustration navigation, Chinese documentation/native screenshots, 120-second music-only video and signed lightweight Windows/Android releases on GitHub and Gitee. README must show the video entry and both Android/Windows rewrite comparisons.

## Current Position
RENovel 1.0.0 is published on GitHub and Gitee. Code, Chinese README/eight guides/coverage ledger, 29 screenshots and the final video are delivered. Implementation f72a4851ab76c3b0cf8734180eb4d4c07e5cf50c passed exact remote CI https://github.com/while4234/renovel/actions/runs/40821349912. Final documentation checkpoint/CI is recorded in ignored delivery-final.json; runtime source remains identical to the accepted packages.

## Recent Actions
- Generation excludes whole-chapter recognition list; allocation and readonly chapter context retained. Real HTTP and long/empty evidence regressions pass.
- Batch image navigation selects correct chapter/scene/asset pages, focuses/highlights and restores batch position. Native focus race fixed using passive effect.
- Native secure writer persists incoming LAN model credentials. Android Keystore plus real connection after process restart passed.
- Original safe three-chapter demo used actual text/image models; roles merged, portraits and referenced scenes generated. Real LAN protocol transfer via ADB forwarding and encrypted config import on both targets passed.
- Original Windows model directory fully restored; all original model/blob hashes and original book listening progress preserved. QA changed listening preferences and added demo data; original books untouched.
- README now starts with video poster/direct MP4 links. Final video11933597bytes,120s,1920x1080,30fps,H264/AAC,original instrumental/no narration; SHA25637c5bf4cc899270401e20ff05f6b55e8c8b63aad3fb14ec9faaefdeb598da2e6.
- Stable releases: https://github.com/while4234/renovel-releases/releases/tag/v1.0.0 and https://gitee.com/RondleLiu/renovel-releases/releases/tag/v1.0.0 (Gitee release 1252213). All nine attachments per source, including the video, passed anonymous SHA256 verification. Both stable discovery endpoints and installed Windows Gitee/GitHub/auto checks passed; original update-source preference restored.
- Initial post-upload GitHub download verification hit ECONNRESET. An identical publisher retry completed without replacing stable attachments. Evidence: publication-retry.log, publication.json, installed-stable-discovery.json and github-readme.json.

## Changed / Relevant Files
- apps/server/src/lib.rs and prompt fixture; apps/ui/src/illustrations/* and navigation regression.
- crates/providers/src/lib.rs, native host adapters: secure-store writer.
- AGENTS.md, version manifests, README.md, docs/guide/, docs/images/, docs/promo/, scripts/render-intro.py.
- scripts/release-promo.mjs/update-release-package.mjs: optional verified video; updater manifests remain package-only.
- Evidence .codex/acceptance-image/20261029-v1-release; packages artifacts/private/updates/1.0.0.

## Validation
- Final check:ci: UI336pass/130optional browser skips, skin26pass, Rust536pass/1existing ignored/0fail. Explicit navigation+promo5/5pass,0skips; tests now registered in normal unit gate.
- Windows final installed navigation/return, actual voice download/cancel/retry/repair/playback, restart/skin and data preservation passed.
- Android native emulator-ui five sizes/four themes passed. Windows OS-size matrix constrained by native minimum; exact five CSS sizes supplemented in installed WebView and labeled overrides. Both compact320x280 dialogs passed. Android390x844 restored.
- Final production APK verified and PackageInstaller confirmation observed from old signed0.2.3 emulator baseline. Cancel dismissed system dialog, but baseline stayed installing until restart; automatic cancel recovery NOT passed. Restart restored idle. Final1.0.0 emulator-ui restored390x844. Phone functions/speech/install behavior remain user-owned.
- release:check/package passed. sourceDigest8df390b3bee776af5a0e56416072b98eb0f83d7e5176d7e49a9aae798d97bcad.
- NSIS3898339d8b2f0294014a076239b68d8c91d02d62f0ebd2eb8a9078758017d38a; APKbac137a2dbc588fcf701ad36261718e7f3e5aa9f2e97c00b92502eabaa104b70; UI-only APKe9590a2c3f4ff294a3027481d0a0a856daf7b73414c941143cfb848bdce6518d.
- Cleanup kept current,management-spacing,background-creation; removed6files/147555255bytes, free41255178240bytes. Historical screenshots/logs retained.

## Blockers / Risks
- Production ONNX fails on x86 emulator; only speech-disabled UI build used there, never published. Both production packages retain runtime without model weights.
- Heavy concurrent compilation/rendering during emulator startup caused FocusEvent ANR overlays even with responsive CDP DOM. Dismiss system overlay and inspect actual PNGs; old baseline also affected. Do not claim DOM success as clean native pixels.
- All29public screenshots reviewed; final characters/batch-selection replacements show no system overlays. Manifest refreshed. Skin-applied remasked above iframe and video rerendered.

## Next Steps
1. No further implementation or publication is pending. Final documentation checkpoint status is in delivery-final.json.
2. User-owned physical-phone checks: real speech, background behavior, upgrade installation and installer-cancellation recovery. Emulator confirmation does not establish physical-phone behavior.

## Notes For Next Session
- Untracked docs/image-jobs-protocol.md appeared during the final checkpoint, after release publication; it is outside this task's changes and was left untouched.
- Toolchain env.ps1 + node-v24.19.0-win-x64, CARGO_INCREMENTAL=0. Native builds final; only test registration/docs changed afterward.
- Installed Windows CDP9384; Android emulator-5556/CDP9385. session.mjs selects visible target. Native Windows uses @oai/sky, not cua.
- Owned local update server8796 was stopped and its ADB reverse removed. No firewall changes; user cancelled Windows security prompt.
- Demo353833ac-98d5-4e88-a743-29d2f3cb5230. Keep original long role aliases or summary refresh recreates duplicates. Android original skin is dark; safe demo custom skin remains saved.
