# Project Handoff

Last updated: 2026-10-30 Asia/Shanghai
Project root: repository checkout
Branch: codex/web-parity-publish
Status: done

## Current Goal
Deliver shared original-only and illustrated exports in native 1.0.5, and improve authenticated Web loading, task/failure visibility and Retry response. Preserve native layout and the user's existing configuration.

## Current Position
- Windows and Android signed production 1.0.5 packages are published on both sources; anonymous package hashes and stable update discovery passed:
  https://github.com/while4234/renovel-releases/releases/tag/v1.0.5
  https://gitee.com/RondleLiu/renovel-releases/releases/tag/v1.0.5
- Shared source b24a5a1 passed exact CI https://github.com/while4234/renovel/actions/runs/41010585794.
- Web-only follow-up 141d4f328055f8bcb7e410204cfdb4e76665f866 is deployed and passed exact CI https://github.com/while4234/renovel/actions/runs/41016803786.
- Native packages and native layout are unchanged by the Web-only follow-up. Final documentation-commit CI is recorded separately in the ignored evidence receipt.

## Recent Actions
- Fixed original-only export statistics and TXT output; illustrated EPUB includes cover and inserted images. Text renders before optional images.
- Audited Web retention per feature: bounded image/reader/prompt caches, revision validation, request coalescing, bounded read recovery and lightweight settings saves. Proxy empty-chunked-GET truncation was reproduced and corrected in deployment configuration.
- Added a secure metadata-only activity endpoint and independent observer. It refreshes two seconds after each response, retains confirmed state during read failures, suspends when hidden, stops on leave and refreshes on return/focus.
- Failure observation updates chapter retry controls and a compact history. Retry immediately acknowledges the click, coalesces duplicate pending commands and prepares only execution metadata and relevant checkpoints.
- Actual HTTPS testing confirmed persisted rewrite output and a neutral image generation. Configuration was never re-imported; models persisted through server restart.
- User confirmed exhausted quota explains the remaining generation failures. Further provider diagnosis/generation tests stopped; test-owned browser closed and test task paused.
- AGENTS.md records desktop/Android/Web parity and Web observation/retention requirements.

## Changed / Relevant Files
- apps/server/src/web_activity.rs; crates/storage/src/rewrite_activity.rs; apps/server/src/lib.rs: secure activity and execution metadata.
- apps/ui/src/web-task-monitor.ts, web-task-status.ts, workbench-frontend.tsx, workbench-bridge.ts: task observation, command feedback and scoped preparation.
- apps/ui/test/web-loading.test.mjs, web-parity-ui.test.mjs, workbench-execution.test.mjs: lifecycle, retries, native guards, Chrome route/failure coverage and bounded test cleanup.
- docs/deployment/web-loading.md; docs/release/1.0.5.md; docs/release/SUPPORT_MATRIX.md; AGENTS.md.
- Ignored evidence batch: .codex/acceptance-image/20261030-v1.0.5-merge-output/.

## Validation
- Final npm.cmd run check:ci passed: UI 374 passed/135 optional browser skips, skin 26 passed, Rust 559 passed/2 ignored; lint, typecheck, contracts and server/UI build passed.
- Explicit Chrome observer regression passed separately. Actual HTTPS four-size checks had no horizontal overflow; navigation stopped polling and return refreshed state. Latest screenshots: web-task-final-*.
- Observed progress interval median 2447 ms; retry acknowledgement 59–71 ms. First provider request fell from 20313 ms to 11156 ms in individual before/after samples; these are not completion-time guarantees.
- Installed Windows original TXT and EPUB with four images passed. Upgrade/reopen preserved projects, model configurations and defaults. Full installed Windows/Android five-size screenshot matrices are in batch/matrix.
- Android native UI acceptance used the documented emulator-ui build. Production APK was separately rebuilt with the full speech runtime and no bundled model weights; the emulator APK was never published.
- Windows installer SHA256: a4b8e790742bcdb0ebb3ebcf76c64970edd55375d36dd87aa73b870272606898.
- Android production APK SHA256: 91d5e07a0715f6a4435c7043d3880a9bcb25c67621a99e1ad4121314cf4bd4aa.
- Deployed server SHA256: 88b1bac56c3f1d17faec7e3d69a0bcb48a9922a6bd36f0d27ca3763685a1b586.
- Deployed UI entry SHA256: 7e594599a6636dfd1dd5893a02bfb8e0008ab2b11f770a40bd23f985710057d7; entry index-Bcorzfgi.js.
- Reviewed acceptance cleanup reclaimed 133156255 bytes, retaining delivered 1.0.5/1.0.4/1.0.3 and the active installation in an older-named batch. Extra obsolete 1.0.1 backup deletion was rejected by automatic approval review with only "blocked by policy"; those backups remain. Free disk after cleanup: 198356013056 bytes.

## Blockers / Risks
- No application delivery blocker. Quota exhaustion is expected; do not restart provider tests.
- Browser reload/closure still ends browser-owned rewrite coordination. The activity observer does not migrate execution to a server-owned worker.
- Physical-phone functionality, speech and upgrade acceptance remain user-owned; emulator UI evidence does not prove those behaviors.
- The earlier desktop offset came from the CDP acceptance harness restoring screen coordinates as the embedded WebView origin. Harness and actual window were corrected; no product CSS workaround was added.

## Next Steps
1. Finish tracking this documentation commit's exact CI and save its terminal receipt locally.
2. Resume provider testing only on a new user request; do not repeat configuration import.

## Notes For Next Session
- Load .codex/toolchains/env.ps1 for Rust/native builds; native target builds are serial.
- Protect the registered desktop installation under the older-named 20261029-v1.0.1-image-recovery batch during cleanup.
