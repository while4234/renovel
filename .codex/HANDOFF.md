# Project Handoff

Last updated: 2026-10-11 10:32 +0800
Project root: `D:\workspace\reNovel`
Branch: `main`

## Current goal

完成两种处理模式、流式自动改写、独立重试策略和双端发布；修复自动运行时重复生成、错误重试后的错误按钮状态、字数不足误判，并确保创建向导只有一个项目级“重试次数”输入。

## Current position

- 自动模式使用有界并发池：总结/识别完成一个章节后立即把它放入改写优先队列；改写占用释放出的并发槽位，自动运行只显示暂停。半自动模式保留阶段审核与 Continue 闸门。
- 总结、场景识别、场景分配、每个场景正文生成分别按章节维护重试计数；模型配置保存供应商独立的 `retryDelaySeconds`，默认 5 秒。项目默认 `autoRetryCount=3`，创建后可在基础配置修改。
- 已接受 `too_short` 的正文结果为可用完成结果，同时保留质量修复入口；已完成章节在模型/模板切换后从自动队列跳过。发布去重集合防止轮询把已完成正文反复标记为新生成。
- `scripts/patch-legacy-modes.mjs` 现在会先移除旧注入再插入一次字段，模型管理页和创建向导资源均幂等；最终 APK 中创建向导 `data-renovel-retry-count` 为 1，模型管理 `data-renovel-retry-delay` 为 1。

## Intentional changed files for the feature commit

- `apps/server/src/lib.rs`
- `apps/ui/src/App.tsx`
- `apps/ui/src/desktop-bundle.ts`
- `apps/ui/src/workbench-bridge.ts`
- `apps/ui/test/workbench.test.mjs`
- `apps/ui/test/workbench-execution.test.mjs`
- `apps/ui/public/workbench/assets/Progress-DLX7DR-T.js`
- `apps/ui/public/workbench/assets/ProjectEditDialog-HBPVTwhR.js`
- `apps/ui/public/workbench/assets/Wizard-DMWAeO_F.js`
- `apps/ui/public/workbench/assets/ModelManagement-CGJkAAxC.js`
- `apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js`
- `scripts/patch-legacy-modes.mjs`
- `scripts/patch-legacy-progress.mjs`

`crates/text/src/split.rs` contains a separate pre-existing numeric-list splitter change and is intentionally left unstaged.

## Validation

- `npm.cmd --prefix apps/ui run typecheck` passed.
- UI unit suite passed: 92/92.
- `cargo fmt --all -- --check` passed.
- `cargo test --workspace --offline` passed (all workspace suites, including 33 server, 45 storage, 85 runtime-core, 31 text, and integration tests).
- `git diff --check` passed.
- Windows release executable rebuilt: `target/release/renovel-native.exe`, 24,262,144 bytes, SHA-256 `2B6D1C031A64A43BB6916433718A921AB860CC7A91BFBAAB28BDEB29A42E62A0`.
- Android arm64 release APK rebuilt and installed: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`, 30,531,818 bytes, SHA-256 `DEBBA16BB6D1C98AE70DA27093232B03DEE34F0A9F79CBC2FBB700C46CA2B793`; `apksigner` v2 verification passed.

## Real acceptance

- PC final release project `e48a8de4-5c21-4773-8eb9-4d1b6f758bc8` used a fresh one-chapter derivative of the supplied text, automatic mode, concurrency 1, target 500, retry 3, AI2API model `8951187e-af18-4689-9cdd-05bef9bf10da`, and the selected template metadata only. Workspace ended with summary `succeeded`, identification `succeeded`, rewrite `current`, quality `passed`, and a non-empty rewrite body. Stage 5 and stage-4 completed events were observed; the running UI exposed pause and no start button.
- Android final release project `f24ed1a5-0369-44e7-8dfa-9a8eea924d15` used the same model/template metadata and automatic mode. Workspace ended with summary/identification `succeeded`, rewrite `current` with text, and stage 5 observed. During execution the UI exposed pause and no start button.
- Desktop UI model editor showed exactly one retry-delay field with value 5; project settings showed exactly one retry-count field with value 3. Android showed the same one-field counts after the final APK install. The final APK archive contains one wizard retry-count marker and one model retry-delay marker. Template content was not read.

## Next steps

1. Future sessions should read this handoff first and continue from `origin/main`.
2. Leave `.codex/` diagnostics, build output, credentials, uploaded novels, and the separate `crates/text/src/split.rs` working-tree change unstaged.

## Commit / working tree

Feature commit `88d1951` and release record commit `6dab244` are pushed to `origin/main`. The only intentional source change left outside those commits is the separate `crates/text/src/split.rs` working-tree change; do not stage it without a separate request.

## Risks / notes

- Model/provider responses remain external and can be slow; retry backoff is bounded by the configured per-model delay.
- Build warnings about unused `load_snapshot_template` and `SyncCoordinator::new` are pre-existing.
