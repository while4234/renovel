# Project Handoff

Last updated: 2026-10-30 Asia/Shanghai
Project root: C:/Users/RondleLiu/.codex/worktrees/web-parity-publish/reNovel
Branch: codex/web-parity-publish
Status: deployed; local/live acceptance complete, remote CI terminal receipts tracked separately

## Current Goal
Keep Web Start/Retry consistent with the shared native executor: reset current failures, retain successful scenes and show the failed scene count/ordinal/cause. Preserve native layout and never repeat configuration import.

## Current Position
- Web scene retry correction is deployed at https://renovel.top, entry index-DDVd0X51.js. Verified candidate and rollback script live in the ignored deployment directory of D:/workspace/reNovel.
- Application source bd90a375da36be02a3f4d3928c7ad7a090e34827 is pushed to origin/main. Full local check:ci passed and copied application files match that tested source byte-for-byte. Exact CI: https://github.com/while4234/renovel/actions/runs/41024477891. Remote CI is still running at this documentation checkpoint; web-scene-retry-ci.json and web-scene-retry-docs-ci.json retain its final application/documentation results, summarized in web-scene-retry-final.json.
- Windows/Android 1.0.5 remain published on GitHub and Gitee. These Web-only guards do not alter native packages/layout or shared retry budgets/queueing.
- No configuration import; after deployment restart, public login retained 19 model configurations and 15 published chapters.

## Recent Actions
- Added authenticated Web metadata reset scoped to selected failed checkpoints; successful allocation/replacement data is retained. Old activity reads are aborted/fenced after reset.
- Added scene ordinals/counts from allocation IDs, avoiding prompt/body/replacement downloads. Selected chapter receives errorInfo; panel distinguishes failed chapters from failed scenes.
- Actual HTTPS read-only acceptance shows 4 failed chapters/5 scenes and specific scene errors. Four viewport checks have zero horizontal overflow.
- After renewed explicit approval, retried only one failed scene: failed 1 -> pending 1, successful sibling remained 1/2. Only that window reached the provider twice; no allocation/sibling regeneration. Both returned HTTP 502 and the scene returned to failed. Reset/reuse/error reporting passed; provider recovery did not.
- Existing logs do not establish the detailed upstream 502 cause. No more model calls are authorized by this bounded test; further diagnosis must use existing evidence or a new user instruction.
- Automatic review initially blocked deployment and then provider testing; each was completed only after the user's explicit authorization and a successful reviewed tool call.

## Changed / Relevant Files
- apps/server/src/web_activity.rs; crates/storage/src/rewrite_activity.rs; apps/server/src/lib.rs: metadata reset, projection and server regression.
- apps/ui/src/web-task-monitor.ts, web-task-status.ts, workbench-bridge.ts: stale-read fencing, scene errors and native guards.
- apps/ui/test/web-loading.test.mjs, web-parity-ui.test.mjs, workbench-execution.test.mjs: reset/reuse/failure cases and shared executor fixtures.
- AGENTS.md; docs/deployment/web-loading.md; docs/release/SUPPORT_MATRIX.md; GIT_NOTES.md.
- Evidence root: D:/workspace/reNovel/.codex/acceptance-image/20261030-v1.0.5-merge-output/.

## Validation
- check:ci passed: UI 376 passed/135 optional skips, skin 26 passed, Rust 559 passed/2 ignored; lint/typecheck/contracts/server+UI build passed. Log web-scene-retry-check-ci.log.
- Explicit real Chrome observer fixture passed, including reset during an in-flight read and subsequent read failure; web-retry-browser.log.
- Actual HTTPS 1280x800,390x844,320x740,844x390 screenshots: web-scene-detail-*.png; web-scene-readonly.json. This is Web acceptance, not new native acceptance.
- Bounded live provider retry: web-scene-retry-live.json. Precisely one unique failed window, two calls, both HTTP 502; successful sibling retained and exact failure visible.
- Deployed server SHA256 1c6cdb1546992a187c32df9851aa6682a2bcdc762ba1391d9cdf4490c442e539; UI index SHA256 6dd2de718024cfafed45b50aee116fe0dd81b2c6b0d779f9a7ab815ac729d0dd.
- Prior source b24a5a1 CI41010585794, Web141d4f3 CI41016803786 and docs b5a56e2 CI41017968294 all passed.

## Blockers / Risks
- The scene still receives HTTP 502 from the request path. Quota restoration alone does not establish its cause; do not claim generation is fixed or infer new publication from fixture checks.
- Browser reload/closure still ends browser-owned rewrite coordination; this change is observation/reset, not a server-owned job scheduler.
- Physical-phone functions/speech/upgrade remain user-owned. Previous native acceptance uses the documented separate Android emulator-ui build; never publish it.
- Optional old 1.0.1 package-backup cleanup was blocked by automatic review and backups remain. Latest three native deliveries plus the older-named active installation are protected.

## Next Steps
1. Consult web-scene-retry-final.json for the terminal CI receipts; if a run is still pending, follow that exact commit to completion. Source and deployment are already published. Do not push the original checkout's private ancestry.
2. The task-owned test browser is closed. The authorized one-scene test is complete; do not run another generation or repeat the configuration import.
3. If asked to investigate HTTP 502 further, distinguish model/provider errors from proxy transport and capture sanitized response evidence without regenerating successful scenes.

## Notes For Next Session
- Original checkout D:/workspace/reNovel contains the running deployment, toolchains, artifacts and an unpushed private ancestor. Publication uses this isolated worktree.
- Native 1.0.5 releases: https://github.com/while4234/renovel-releases/releases/tag/v1.0.5 and https://gitee.com/RondleLiu/renovel-releases/releases/tag/v1.0.5.
- Load original .codex/toolchains/env.ps1 for Rust/native commands. Native target builds are serial.
