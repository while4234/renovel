# Project Handoff

Last updated: 2026-10-28 Asia/Shanghai
Project root: C:/Users/RondleLiu/.codex/worktrees/offline-listening/reNovel
Branch: codex/offline-listening
Status: ready_for_review

## Current Goal
Deliver offline Chinese listening and the user's follow-up fixes: external official links, useful voice choice, configurable ahead-of-play synthesis without visible queue statistics. First listening release FULL; later builds LITE unless explicitly requested full.

## Current Position
Implementation and serial Windows/Android lightweight builds are complete. Final Windows package is installed and functional smoke passed. check:ci, release server build and release:check passed. Implementation commit:85ed5db. Exact delivery HEAD, push state and terminal CI result are maintained in the ignored delivery.json beside the acceptance receipt.

## Recent Actions
- Single shared reader and native session, sherpa2.0.1, Android Media3 service, player/read-along, secure model management and full/lite packaging implemented.
- Prefetch 1–8 (default3), 28/56-grapheme fragments, same-model warm speaker switching, hidden diagnostics. Official-source links open the system browser. Kokoro chooser has official zf identities, same-text auditions, favorites, search and personal notes; no invented official style labels.
- Fixed overlay sizing after desktop breakpoint transitions, preference storage failure handling and optional skin-cache quota failure. Android packaging now includes license notices and verifies their presence.
- Windows: 47 screenshots across 5 native WebView2 CSS sizes, four themes and 320x280 dialogs; final installed UI hashes identical, two final package spot-check screenshots, repeated functional smoke passed. Additional phone-size captures are Windows-only supplemental evidence.
- Windows full-to-lite upgrade preserved29 model/progress file hashes; restart stays idle and preserves prefetch. Default cold audio1.266s/native RSS increase145MiB; prior30-minute run completed without sampled buffering/errors. Kokoro warm speaker switch had0ms model reload.
- User confirmed speech works on their phone and explicitly requested no more emulator speech tests. New Android UI screenshots and real-device background/media/performance tests remain unobserved here.

## Changed / Relevant Files
- crates/listening, crates/application/src/reader.rs, crates/contracts/src/listening.rs: core, shared text and contracts.
- apps/native/src-tauri/src/listening*, tauri-plugin-android-bridge/ListeningService.kt: native hosts.
- apps/ui/src/listening, contracts/tts-catalog.json, scripts/*listening*, scripts/native-build.mjs: UI/models/packages.
- docs/offline-listening.md, AGENTS.md, docs/release/README.md, GIT_NOTES.md: policy, evidence and limits.

## Validation
- Final serial desktop installer and Android arm64 release builds passed. Installed final Windows smoke and UI byte-equivalence passed.
- Initial full check stopped on CRLF contract-file checkout differences; generate:contracts fixed it with no semantic diff. Rerun passed: UI320/120 optional browser skips, skin26, Rust521/1 existing ignored, zero failures, server/UI build.
- No Android native-layout acceptance claimed. API35/37 ARM translation fails in ONNX initialization before UI; the user owns handset functional acceptance.
- Evidence (ignored): D:/workspace/reNovel/.codex/acceptance-image/20261028-offline-listening/; acceptance-receipt.json, windows-final-screenshot-index.json, windows-delivery-functional-smoke.json, windows-delivery-ui-equivalence.json, packages/final-sha256.json.
- Final LITE SHA256: portable `398e4b9872df95198a6f9649c26dca1141bc23717387ab9949857c51cb815eed`; NSIS `72542654669790614023f13d10b24ec5ce8e43b1f96af38df941861e99837631`; APK `f89910a61ec7d74073b5e3fef7acc24a1af113d66be67e4eb14d585789e52c0a`. Installed NSIS executable has a separate bundle-marker hash `3a75e9cc2d3a2763307ddc225cdc7bf94e8a9e1db80ec167e1e20dc31592930e`.

## Blockers / Risks
- New Android native layout is unobserved. Do not relabel Windows phone-width screenshots or handset speech confirmation as Android layout acceptance.
- The original D:/workspace/reNovel checkout has concurrent updater development. This worktree excludes it; do not overwrite or stage updater changes there. Shared toolchains are junctions; Cargo target is independent in the task-owned listening-isolated-target cache. No subagents used.

## Next Steps
1. Review delivery.json for exact delivered commit and CI conclusion.
2. User-owned Android native UI/background/media/performance verification remains.
3. Future releases default to lightweight packages; retain model/progress data and this task's isolated source until concurrent updater work is reconciled.

## Notes For Next Session
- Source .codex/toolchains/env.ps1; prepend local node-v24.19.0-win-x64. Native builds must stay serial.
- Installed Windows app: evidence/installed-windows/renovel-native.exe, CDP9378. Uses existing app data; never change user manuscripts. Test favorites were removed and default prefetch3 restored.
- Final package filenames: packages/windows-final-lite-setup.exe, windows-final-lite-portable.exe, android-final-lite.apk. Prior FULL verification packages also remain in evidence for upgrade provenance.
