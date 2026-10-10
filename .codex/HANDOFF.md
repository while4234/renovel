# Project Handoff

Last updated: 2026-10-10 11:15 +0800
Project root: `D:\workspace\reNovel`
Branch: `main`
Status: LAN sync fix complete; final desktop and Android release artifacts rebuilt; committed and pushed to origin/main

## Current Goal

修复电脑端与 Android 端的局域网项目同步，并让同步范围默认只包含完整项目；工程模板和模型配置只有显式勾选后才传输。完成桌面端和移动端重新打包、验证、提交和推送。

## Current Position

同步监听绑定所有局域网接口并公布可连接地址；配对后的可信设备可在不重复输入一次性配对码的情况下预览和执行。项目数据使用有界 Noise 分块传输，支持大项目和空墓碑；项目缺少本地记录时重复应用删除墓碑是幂等的。项目范围包只携带项目快照、源文、拆分、运行和结果，未勾选的全局模型/模板只创建无内容占位绑定，用户可在同步后重新配置。

## Changed / Relevant Files

- `apps/server/src/sync.rs`: LAN address advertisement, trusted-session handling, scoped plan validation, chunked fetch/apply, zero-byte entities, bidirectional integration coverage.
- `crates/storage/src/sync_package.rs`: scope-aware project package export and dependency placeholders.
- `crates/storage/src/lib.rs`: project tombstone idempotence and scope-aware catalog payloads.
- `apps/ui/public/workbench/sync-center.js`, `apps/ui/public/workbench/index.html`, `apps/ui/src/native.ts`, `apps/ui/src/sync-center.ts`: default scope/direction, pairing/session UX, Android cold-start retry, cache version.
- `apps/ui/test/ui-baseline.test.mjs`, `docs/adr/0008-lan-sync.md`, `docs/platform/android-lan-sync.md`: regression coverage and operator documentation.
- `GIT_NOTES.md`: final validation and artifact record.

## Validation

- `cargo test -p renovel-server --offline`: 33 library + 3 binary tests passed, including native two-host bidirectional sync.
- `cargo test -p renovel-storage --offline`: 43 tests passed, including scoped package and missing tombstone cases.
- `cargo test -p renovel-sync --offline`: 6 tests passed.
- UI typecheck passed; UI unit suite passed 83/83; legacy baseline passed 27/27.
- `node scripts/sync-simulation.mjs` passed real TCP + pairing + Noise + manifest apply.
- Targeted rustfmt checks and `git diff --check` passed. Full workspace rustfmt reports an unrelated pre-existing import-order change in `crates/application/src/wizard.rs` and that file remains unstaged.
- Clean API 37 emulator acceptance with the final arm64 APK: new Android device paired to the desktop, project-only preview listed 8 receives and 43 deletes, combined execution received all 8 projects, applied 43 tombstones, and returned 0 errors. Android `/api/projects` returned 8 rows. Models/templates remained local placeholder rows with no imported document or credential content.
- Final Windows desktop build: `target/release/renovel-native.exe`, SHA-256 `D138694A2A71BBD477EC30EBF69EDB328DA8A094FD9F13D9A6A13AC026B69D86`, 24,161,280 bytes.
- Final Android arm64 release build: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`, SHA-256 `6FFC68696B1E25DFB78BBEF56CFFD151F0F3E8EBE1149D42BF6341E60E826BE`, 30,459,822 bytes; APK Signature Scheme v2 verified.

## Blockers / Risks

- No blocker for this task. Unrelated dirty files in the shared worktree (`apps/ui/public/workbench/bridge.js`, `apps/ui/src/workbench-bridge.ts`, `apps/ui/test/workbench*.test.mjs`, `crates/application/src/wizard.rs`, and local ignored diagnostics) must remain unstaged.
- No credentials, API keys, cookies, or raw novel/template source are recorded here.

## Next Steps

1. The implementation commit is pushed to origin/main.
2. Leave unrelated shared-worktree changes unstaged.
