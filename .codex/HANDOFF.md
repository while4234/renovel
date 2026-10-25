# Project Handoff

Last updated: 2026-10-25 09:48 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
Deliver A2E official ratio/resolution support, lowest-tier defaults, model picker focus and Windows/Android template-name centering; build/install/inspect both, then commit and push as authorized.

## Current Position
Release q (20261025q, schema28) is built, installed and fully accepted on both native platforms. Implementation commit85d48aa has been pushed to origin/main; delivery notes follow in a documentation commit. Concurrent maintenance commits and notes are preserved.

## Recent Actions
- Shared profiles cover19 bare A2E generation models and old names; revision3 capabilities persist through create/update/startup/sync.
- Resolution selectors use lowest effective tiers, with explicit request fields/native Qwen pixels and validation. Unsupported models show disabled 默认. Switching models prefers supported2:3.
- Dropdown pointer opening avoids automatic keyboard; manual search works. Template inputs center on Windows32px/Android44px, measured centerDelta0.
- Z-Image's automatic edit binding stays empty; model DTO now returns the saved follow flag. Native save/reopen and real catalog selection pass.
- Both apps restarted;22 fixture profile hashes each unchanged. Temporary models removed, original model hashes and job ID lists unchanged.

## Changed / Relevant Files
- crates/capabilities/src/images.rs, images/resolution.rs, images/tests.rs: official capabilities and tier validation.
- crates/providers/src/image_capabilities.rs, images.rs; domain/application/storage illustration modules: wire fields and durable values/hashes.
- apps/server/src/lib.rs and illustration modules; contracts/illustration.schema.json; packages/contracts/src/illustration.ts.
- apps/ui/src/illustrations model/generation modules; apps/ui/public/workbench/mobile.css, generated UI/cache q; UI tests.
- docs/a2e-image-ratios.md: official sources, exact tiers, final validation and package hashes. GIT_NOTES.md: delivery/rollback facts.

## Validation
- Full Rust452pass/1existingignored; final provider3pass and model HTTP3pass. Final UI370pass/0skip, skin25pass; types/fmt/diff/contracts96definitions35HTTP5bridge passed.
- Both native UIs22 configurations/195 default-tier options; all tiers and2:3 defaults passed. Windows actual catalog44 includes37 A2E profiles;401 pure local AI2API mappings pass with0 paid calls.
- Both template inputs centerDelta0; Android keyboard false on picker open, true on manual search. Screenshots directly inspected.
- Installed resources match source; installed APK hash matches build; WindowsEXE only differs by3byte NSIS marker. Final Android/Windows build logs q-build-*.log.
- Restart22 model hashes unchanged each; cleanup preserves Windows8models30jobs, Android11models16jobs. No edits to manuscripts/templates/images.

## Blockers / Risks
- None. Implementation and native acceptance are complete; final documentation push is the only remaining delivery action.
- Unknown model names keep conservative or explicit metadata. Actual paid A2E generation was not run; HTTP transport and local relay conversion are tested.
- Unrelated disk cleanup blocked supplementary deletions remain untouched; see docs/maintenance/disk-cleanup-2026-10-25.md.

## Next Steps
1. No remaining product changes. Final delivery notes are committed and pushed immediately after this update; verify origin/main matches HEAD.
2. Future model additions should update reviewed profiles with official evidence and increment source revision.

## Notes For Next Session
- Final artifacts: apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk and target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe.
- Ignored final evidence .codex/acceptance-image/20261025/q-native/{android,windows}; q-ui-final.log, q-model-http.log, q-payload-mapping.json, q-installed-packages.json.
- Native API readiness follows WebView socket; use native-ready.cjs before UI verification. CDP Windows9223/Android9222. Android adb reverse8787 restored.
- No subagents. D:/AI2API user changes remain untouched. No private data, credentials, packages or screenshots enter Git.
