# Project Handoff

Last updated: 2026-10-30 00:57 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
Deliver 1.0.3: persist the default image model across reopening; enqueue individual failed-chapter retries in the current shared rewrite pool; optimize Kokoro listening throughput and buffering.

## Current Position
1.0.3 is published on GitHub and Gitee. Accepted source 6b564320d00a2ccbeb37098e13524b387bf94085 passed exact CI and all local/native release gates. Both sources' eight attachments and stable update discovery are verified. The final documentation checkpoint, its exact CI result and normal-app cleanup are recorded in the ignored evidence file delivery-final.json.

## Recent Actions
- Published https://github.com/while4234/renovel-releases/releases/tag/v1.0.3 and https://gitee.com/RondleLiu/renovel-releases/releases/tag/v1.0.3 (Gitee1254599). Installed Windows gitee/github/auto discovery passed; original source preference restored.
- Legacy defaults loader dropped imageModelId; save/reopen/resave regression fixed.
- Semi/automatic live retries now enqueue before recovery, deduplicate pending/active work, share provider slots, preserve successful scenes, and cancel queued work on pause. Actual Retry buttons verified with controlled local HTTP fixtures at concurrency1/2 on both installed platforms.
- Kokoro now has at most2 scoped synthesis lanes sharing one resident engine on >=4 CPU devices; other devices/light model remain serial. Pending map handles out-of-order completion and generation cancellation. Startup/rebuffer reserves one following segment; auditions/end/single-segment preference do not wait.
- Same fixed26.2sec Kokoro INT8 audio: serial21.58/21.99sec vs parallel13.08/13.08sec (~40% less wall time). Installed Windows played21segments over84sec, one3969ms buffering episode, firstaudio6197ms. Pause/seek/resume/speed/engine switch passed. Original listening preferences/history restored afterward; restart idle.
- Final Windows installer and Android UI-only APK rebuilt/installed; normal Android production APK rebuilt afterward. 20default-model screenshots/platform (5sizes x4themes), retry states on both platforms, Windows speech screenshots. All12projects/19models retained across restart.
- Cleanup retained1.0.3/1.0.2/1.0.1, removed4obsolete1.0.0packages, reclaimed72552116bytes. Registered Windows installation remains in1.0.1batch; protect it.

## Changed / Relevant Files
- apps/ui/src/workbench-bridge.ts; apps/ui/public/workbench/bridge.js; Progress asset + patch script; execution/catalogue regressions.
- crates/listening/src/session.rs, session_tests.rs, synthesis.rs and synthesis/worker.rs; examples/tts_throughput.rs; model-validation lifetime comment.
- Version manifests/Cargo.lock; docs/release/1.0.3.md; listening docs.
- Evidence .codex/acceptance-image/20261029-v1.0.3-default-image. session.mjs connects installed Windows9384 or Android9385/emulator-5556.

## Validation
- Final full UI345passed/130optional browser skips; skin26; Rust554passed/1existing ignored/0failed. Listening21 tests, model regression7/7 and focused queue5/5 passed. Optional browser skips are not native acceptance.
- Native receipts: upgrade.json, restart.json, speech-restart.json, windows-speech-native.json, windows/android-retry-1/2.json, matrix/*-receipt.json, installation-proof.json.
- Production installer d2e1ab0d69cf54cc0745f692a2ac767586f446d8ed1dfd9233582da8e7230a2b; APK57d0d6f0723ce8f8b39e858c15b1961e5ecdb4cd4352a45878bdba945d75c239.
- UI-only APK8d0df248cd7fc5032c350654d61cee8d55c0ed430b6b341a5dcc2c7b2916d3dd; speech-disabled, NEVER publish. Portable1d811fb67aedf4220cd66fc6cbf901ca49b6314bb0eadf7ebea3565b0d3144e9 matches installed binary except expected UNK/NSS marker.
- Final check:ci, release:check and signed release:package passed. SourceDigest5ed2b5e7173d2656fc27d57444470559bb3470011fa086d3c40c0d49c9faf265. Exact source CI succeeded: https://github.com/while4234/renovel/actions/runs/40913672997.
- acceptance-receipt.json, source-ci.json, publication.json, anonymous-latest-manifests.json and installed-stable-discovery.json record release verification. Final cleanup preview found no additional obsolete packages; retained latest3batches, free9070112768bytes at preview.

## Blockers / Risks
- No blocker. Production Android ONNX x86 emulator crash documented; UI-only build validates non-speech UI. Phone speech/performance/upgrade remains user-owned. Kokoro standard not separately benchmarked; same scheduler covered.
- Do not claim no buffering: one4sec gap observed. Raw throughput gains are desktop-only measurements.

## Next Steps
1. Use delivery-final.json for the final documentation commit/CI and cleanup receipt; no runtime rebuild or republish is needed for documentation-only changes.
2. User can update via Settings -> App update. Physical-phone listening performance/background/upgrade remains user-owned.

## Notes For Next Session
- No agents. No paid image/text calls used this turn. Auth must never be printed. github() helper ignores inherited tokens; configured gh auth is valid.
- Windows CDP Browser.setWindowBounds changes the actual child WebView2 controller, NOT the OS host. Matrix captured with host maximized2560x1392 so every requested viewport fits. Receipts accurately label installed-native-WebView2-controller-bounds; no device metrics emulation. Full native capture windows-native-controller-proof.jpg confirms1280x800 controller inside host. This follows existing offline-listening acceptance method.
- Native sky global rnWindow from live list_windows. Filter tool results: text(c.text) for text, image(c) for images; NEVER text(entire result) because screenshots contain huge base64. Tool auto-attaches images even if JS prints only dimensions.
- Reader open adapter timed out waiting for a missing data attribute on the old fixture project; actual reader context was correct, and real Listen button succeeded. Recorded smoke uses actual native engines and UI, not injected source.
- Start cleanmain e2a7503. GIT_NOTES huge: prepend compact new entry, never dump fullfile. Python Path.replace cannot cross drives; native Move-Item for generated WAV evidence.
