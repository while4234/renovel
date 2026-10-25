# Project Handoff

Last updated: 2026-10-25 08:15 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
Deliver official A2E image ratios persisted across gateways, automatic portrait defaults on model switch, ratio-only output notices, and Android template-name alignment. User requires both packages installed and screenshot-verified before commit/push.

## Current Position
Release m (20261025m/schema28) complete and installed on Windows and Android emulator. All scoped acceptance passed. Implementation75bd06e committed and pushed to origin/main; final delivery notes follow.

## Recent Actions
- Shared reviewed profiles cover13 A2E models, exact names with gateway prefixes, official pixel presets for Qwen; Flux excludes21:9.
- SQLite models.config_json holds profile/source/version, with idempotent legacy upgrade and create/update/startup/sync normalization. Explicit limits take precedence.
- Model switching selects native2:3, then closest portrait, square/available; size changes clear stale prompts. Output mismatch compares aspect ratios within2%, preserving originals.
- Android Arco name wrapper/input center aligned at44px, including keyboard shown. Both installed UIs exercised13 models/110 options and verified persistence across restart.
- Real Windows AI2API catalog64 entries includes50 A2E aliases/operations with official ratios. No paid generation requests.
- Temporary13 models per platform removed; baseline models/jobs preserved. Windows70 business tables identical; only model tombstones and sync metadata changed.

## Changed / Relevant Files
- crates/capabilities/src/images.rs, images/tests.rs: shared profiles and normalization.
- crates/providers/src/image_capabilities.rs: capability discovery/configuration.
- crates/storage/src/model_image_capabilities.rs, lib.rs: durable upgrade/write paths.
- apps/ui/src/illustrations/state.ts, generation-panel.tsx, components.tsx: defaults/notices.
- apps/ui/public/workbench/mobile.css: Android name alignment; workbench-entry.ts/index.html: cache m.
- docs/a2e-image-ratios.md: official sources, limits, package checksums and acceptance.
- Local ignored evidence: .codex/acceptance-image/20261025/m-native/{android,windows}/.

## Validation
- Rust workspace441passed/1existingignored; UI366passed/0skipped; skin25passed.
- Typecheck, contracts92definitions/35HTTP/5bridge, cargo fmt and git diff checks passed.
- Both native packages built serially and installed; static resource checks match final source, Android installed APK hash matches. Windows EXE differs from build only by Tauri NSS package marker3bytes.
- Installed snapshots:13 models/110 options each, restart hashes unchanged; Android screenshots include keyboard and template centerDelta0.
- AI2API mocked pytest49 +103 pure payload mappings passed; non-square HTTP dispatch covered by reNovel server tests.

## Blockers / Risks
- None for requested scope. Seedream resolution-tier forwarding and Flux custom/match-input special modes remain outside this ratio change; see doc.
- Unknown model names keep conservative/explicit capabilities. Some old metadata without a recognizable system provenance intentionally stays authoritative.
- A Windows test firewall permission dialog appeared; no permission was granted or security setting changed. Native WebView screenshots verified actual installed content.

## Next Steps
1. No remaining work for this scoped request; use installed release m or the documented packages.
2. Future model additions should update the reviewed shared profiles and increment source revision with official evidence.

## Notes For Next Session
- APK: apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk; Windows installer: target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe.
- Installed apps stay available. Android390x844/density160 and original hardware-keyboard setting restored. Fixture-only remembered model selections removed.
- Earlier picker/history release l remains in Git history. Do not reuse its artifacts for this change.
- No subagents were launched. Local AI2API source unchanged; no credentials or user content in Git.
