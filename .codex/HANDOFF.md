# Project Handoff

Last updated: 2026-10-25 08:41 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
Complete the user's C/D disk audit and safe cache cleanup while preserving the delivered release m. Provide commands for old data and supplementary deletion targets left for user judgment.

## Current Position
Disk cleanup: 87 targets deleted, about 49.42 GiB of actual space recovered; C has about 12.93 GiB free and D 66.82 GiB. Five supplementary targets (18.32 GiB) were blocked before execution and remain. Chinese report, commands and receipts: D:/DiskCleanupReports/20261025.

Release m (20261025m/schema28) remains installed on Windows and Android emulator. Implementation75bd06e and delivery notesac43b95 were already pushed; this maintenance does not change the product or authorize another push.

## Recent Actions
- Deleted reviewed build/incremental caches, old installers and crash dumps. All 87 targets absent; 388 tracked files and both current release packages had unchanged hashes before these notes.
- Verified 2,193 quarantined media copies against retained originals; supplementary deletion was blocked with only `blocked by policy`. Preserved them and supplied manual commands; did not retry the same deletion with another tool.
- Shared reviewed profiles cover13 A2E models, exact names with gateway prefixes, official pixel presets for Qwen; Flux excludes21:9.
- SQLite models.config_json holds profile/source/version, with idempotent legacy upgrade and create/update/startup/sync normalization. Explicit limits take precedence.
- Model switching selects native2:3, then closest portrait, square/available; size changes clear stale prompts. Output mismatch compares aspect ratios within2%, preserving originals.
- Android Arco name wrapper/input center aligned at44px, including keyboard shown. Both installed UIs exercised13 models/110 options and verified persistence across restart.
- Real Windows AI2API catalog64 entries includes50 A2E aliases/operations with official ratios. No paid generation requests.
- Temporary13 models per platform removed; baseline models/jobs preserved. Windows70 business tables identical; only model tombstones and sync metadata changed.

## Changed / Relevant Files
- docs/maintenance/disk-cleanup-2026-10-25.md, GIT_NOTES.md: maintenance scope, actual space gains and blocked follow-up.
- crates/capabilities/src/images.rs, images/tests.rs: shared profiles and normalization.
- crates/providers/src/image_capabilities.rs: capability discovery/configuration.
- crates/storage/src/model_image_capabilities.rs, lib.rs: durable upgrade/write paths.
- apps/ui/src/illustrations/state.ts, generation-panel.tsx, components.tsx: defaults/notices.
- apps/ui/public/workbench/mobile.css: Android name alignment; workbench-entry.ts/index.html: cache m.
- docs/a2e-image-ratios.md: official sources, limits, package checksums and acceptance.
- Local ignored evidence: .codex/acceptance-image/20261025/m-native/{android,windows}/.

## Validation
- Disk maintenance: 87/87 absence checks; 388/388 tracked-file SHA-256 comparisons; Windows installer and Android APK hashes unchanged. No product tests rerun for cache deletion.
- Rust workspace441passed/1existingignored; UI366passed/0skipped; skin25passed.
- Typecheck, contracts92definitions/35HTTP/5bridge, cargo fmt and git diff checks passed.
- Both native packages built serially and installed; static resource checks match final source, Android installed APK hash matches. Windows EXE differs from build only by Tauri NSS package marker3bytes.
- Installed snapshots:13 models/110 options each, restart hashes unchanged; Android screenshots include keyboard and template centerDelta0.
- AI2API mocked pytest49 +103 pure payload mappings passed; non-square HTTP dispatch covered by reNovel server tests.

## Blockers / Risks
- Disk maintenance: five supplementary paths remain due to automatic approval rejection; user has exact commands. Detailed reason unavailable. No further automated deletion retries.
- No product blocker. Seedream resolution-tier forwarding and Flux custom/match-input special modes remain outside this ratio change; see doc.
- Unknown model names keep conservative/explicit capabilities. Some old metadata without a recognizable system provenance intentionally stays authoritative.
- A Windows test firewall permission dialog appeared; no permission was granted or security setting changed. Native WebView screenshots verified actual installed content.

## Next Steps
1. User can review D:/DiskCleanupReports/20261025 and selectively run the supplied deletion commands. Keep data/backups unless the user decides they are no longer needed.
2. Future model additions should update the reviewed shared profiles and increment source revision with official evidence.

## Notes For Next Session
- A final post-cleanup check saw concurrent uncommitted edits in crates/capabilities/src/images.rs, crates/capabilities/src/images/tests.rs, and crates/providers/src/image_capabilities.rs. They appeared after the cleanup hash audit; this disk task did not edit, stage or revert them. Recheck live Git state before continuing product work.
- APK: apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk; Windows installer: target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe.
- Installed apps stay available. Android390x844/density160 and original hardware-keyboard setting restored. Fixture-only remembered model selections removed.
- Earlier picker/history release l remains in Git history. Do not reuse its artifacts for this change.
- No subagents were launched. Local AI2API source unchanged; no credentials or user content in Git.
