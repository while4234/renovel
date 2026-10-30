# Project Handoff

Last updated: 2026-10-30 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: delivered; cleanup deferred at user request

## Current Position
MeloTTS is the fourth downloadable voice package in1.0.4. Published source 5558638603e217fe8adb6f91a2701c562d90f210; application source 1f050ec969b32e824a41fd135de3170cb218d964 passed exact CI https://github.com/while4234/renovel/actions/runs/40983773787. Stable releases: https://github.com/while4234/renovel-releases/releases/tag/v1.0.4 and https://gitee.com/RondleLiu/renovel-releases/releases/tag/v1.0.4 (Gitee1255094). All8attachments per source anonymously hash-verified; both latest manifests resolve1.0.4. Installed Windows gitee/github/auto discovery passed and original source restored. Final release-tooling check:ci passed UI348/130optional skips,skin26,Rust554/1existing ignored. Release-source CI https://github.com/while4234/renovel/actions/runs/40985225768 and final documentation CI terminal results are retained in published-ci.json/docs-ci.json/delivery-final.json.
User explicitly requested the publish-first rule in root AGENTS.md. It now permits publication before pending full/remote CI using --publish-before-ci, while keeping native readiness/signature/hash checks and refusing known failed checks. Tooling-only changes reuse verified native packages with a refreshed source digest. Post-publication checks remain mandatory.

## Implementation / Artifacts
- Official vits-melo-tts-zh_en, one female voice, speaker0/original ZH, MIT,44.1kHz; archive167006755bytes, SHA256e58351ed7149f290a54534538badd4077cdbe6fddc964b24d0bee870415d1514, reserve200000000bytes. English limited to bundled lexicon.
- VITS dict loading; catalogue descriptions/tags;320x280voice-note scrolling fix. Original3models/default retained; production installers contain speech runtime without weights.
- NSIS d52803c81bc83f47d8c084d2cd1411e84a3a41c618247e67be75e795437753dd; production APK856538fcf9f1d87eaaddf4c9d2960fc5de4c73f54e95bdf143ac938504156d35. SourceDigest f8396cc7186b279333f36b07eea437febd7c8c1cb0f2c01f125423b1fef6d100.
- UI-onlyAPK1902185ec46c738ac488b85fcd2c0e74cd2a67c37f6949dd387754d7868d101e was never published. Native artifact hashes unchanged by subsequent release-tooling edits.

## Validation
- Evidence .codex/acceptance-image/20261030-v1.0.4-melotts. Windows actual download/cancel/retry/install, preview,6narration segments,repair,upgrade/restart passed.12projects/19providers preserved;3listeningJSONfiles restored byte-identically; Melo retained with no autoplay.
- Windows41screenshots use actual installed WebView2 controller bounds inside maximized2560x1392host, not OS-window resizing. Android UI-only42screenshots use real absent state plus a read-only ready-state fixture for the voice chooser.5sizes x4themes and320x280note;44/44px input visibility both targets. Android390x844restored.
- Full final local gate: UI348passed/130optional browser skips,skin26,Rust554/1existing ignored,0failed. Release checks/package passed; release-tooling9targeted tests passed. Publication-time pending status preserved in acceptance-at-publication.json.
- Final exact CI and owned-debug shutdown are recorded in delivery-final.json. App source CI passed before publication; release-tooling and documentation CI are followed after publication under the new rule. Repair any failing result rather than weakening assertions.

## Limits / Follow-up
- Physical-phone speech/performance/background/upgrade remain user-owned. Known production ONNX ARM translation crash on x86 emulator; no Android speech claim from UI-only acceptance.
- User prioritizes publication and wants unused files deleted, not compressed. Automatic review rejected generated-cache/old-package deletion with blocked by policy; none deleted. Earlier NTFS compression retained20.6GB logical incremental files in10.3GB and recovered10.1GB, allowing full tests to pass. Cleanup deferred; see cleanup-blocked.json and retention-plan.json.
- Preserve models, user data, current packages and registered Windows install in20261029-v1.0.1-image-recovery/installed-windows. Intended distribution retention:1.0.4/1.0.3/1.0.2; obsolete1.0.1top-level backups72967260bytes still present. Default cleanup ordering misranks the old-named active installation; do not delete it.
- Users update through Settings -> App update, then download MeloTTS in 音色与模型. No subagents used. Evidence and model files remain ignored.
