# Project Handoff

- Updated: 2026-10-08 19:45 +08:00
- Status: release-ready; implementation committed and final acceptance completed.
- Goal: 修复总结/识别失败重试、跳过保留原文、模型切换、合并放行、524/transport 错误处理、场景唯一锚点和处理状态挂死，并重新打包桌面端与 Android 端。
- Current position: shared UI bridge, server retry path, provider deadline/error classification, summary scene dedup, static legacy bundle patch, and regression harness are complete. Implementation commit is `b17fc73`.
- Changed files: `apps/server/src/lib.rs`, `apps/ui/src/workbench-bridge.ts`, `apps/ui/public/workbench/assets/Progress-DLX7DR-T.js`, `apps/ui/package.json`, `apps/ui/test/workbench.test.mjs`, `apps/ui/test/workbench-execution.test.mjs`, `crates/application/src/summary.rs`, `crates/providers/src/lib.rs`, `scripts/patch-legacy-progress.mjs`, `Cargo.lock`.
- Real desktop acceptance: final `target/release/renovel-native.exe` was launched against the existing local data store. Project `8990b314-13d4-48af-a7c4-e55d45083d88`, run `55d6376a-3eb0-4b0d-9c0c-75332343b6f8`: 11 chapters, 11 summary successes, 11 identification successes, 0 errors, completed. Current project model is AI2API id `8951187e-af18-4689-9cdd-05bef9bf10da`; the old run’s immutable snapshot retains its historical LOVE-GPT id, while manual current-model retries use the project’s current binding.
- Validation: full Cargo workspace tests passed; UI targeted execution/workbench tests 35/35; contracts, Rust formatting, diff checks, UI build, desktop build, and Android arm64 release build passed. APK `apksigner` verification passed with v2 signature.
- Release artifacts: desktop `D:\workspace\reNovel\target\release\renovel-native.exe`, SHA-256 `060A7A10C7A5B14EA1E4F73E70F068D3E46289E622EAC67938BF21650397A86D`; Android `D:\workspace\reNovel\apps\native\src-tauri\gen\android\app\build\outputs\apk\arm64\release\app-arm64-release.apk`, SHA-256 `2CC87A8BC2B6811F2A79A8E4B27544A48BE1CCC993208A30B2AB6949AA1CFA91`.
- Root-cause notes: LOVE’s 524 was an upstream gateway timeout observed before the application deadline; AI2API’s overload response is a separate provider error. Provider reads are now bounded by one deadline and expose safe transport detail. Unique scene anchors and skip approval filtering prevent `SCENE_APPROVAL_FAILED` for skipped chapters.
- Evidence: ignored `.codex/final-acceptance-ai2api.json` contains only IDs, counts, statuses, and model metadata; no novel text or credentials were staged.
- Next step: deliver both artifact paths and acceptance results; do not stage `.codex/` runtime evidence, `assets/`, or experiment documents.
