# Project Handoff

Last updated: 2026-10-18 22:20 +0800
Project root: D:/workspace/reNovel
Branch: main
Status: ready_for_review

## Current Goal
修复局域网同步预览因缺失 Blob 中断的问题，并让损坏项目以结构化 issue 隔离；恢复项目本地提示词策略显示；完成 Android release 构建与回归验证。

## Current Position
- 项目导出会从同项目持久化的、经 SHA-256 校验的旧同步包恢复缺失 Blob；无可恢复副本时返回 SYNC_PROJECT_BLOB_MISSING。
- 同步目录刷新会保留健康项目，把损坏项目写入 manifest/preview issues，桌面同步 UI 显示项目、错误码和原因。
- legacyProject 优先把 project settings 中的 rewriteTemplateDocument/templateDocument/summaryTemplateDocument 暴露为 customPrompts，因此全局模板 Blob 缺失时项目提示词策略仍可显示。
- 既有同步 transfer、进度、事件游标、Android 工作台启动恢复和 176/176 拆分进度修复保持不变；未修改另一个窗口的工作台导航实现。

## Recent Actions
- 新增存储回归：缺失 Blob 可从旧同步包恢复；没有备份时健康项目继续列出且返回结构化 issue。
- 新增 server manifest issue 回归、同步预览 issue UI 和项目提示词 hydration 回归。
- 构建 UI、Windows release EXE、Android arm64 release APK。
- 最新 APK：apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk，SHA-256 BEB9670251A8ABC06A8E0C5B0EC906DF8F6AEBB574F533AAE1BB65518DC8628B，APK v2 签名校验通过。
- 模拟器冷启动后工作台显示 2 个项目，无 0 项/loading；现有 API/工作台/阅读器验收证据保留在 .codex/，不纳入提交。

## Changed / Relevant Files
- crates/storage/src/sync_package.rs: Blob 引用收集、旧同步包校验回源、缺失 Blob 结构化错误。
- crates/storage/src/lib.rs: 同步目录 issue 隔离及存储回归测试。
- crates/sync/src/lib.rs: SyncManifestIssue 和 manifest issues。
- apps/server/src/sync.rs: issue 进入 preview/manifest，健康项目仍可执行。
- apps/ui/public/workbench/sync-center.js, mobile.css: 预览 issue 展示。
- apps/ui/src/workbench-bridge.ts: 项目本地提示词策略 hydration。
- apps/ui/test/ui-baseline.test.mjs: 同步 issue/提示词回归断言。

## Validation
- cargo test -p renovel-storage --lib --offline: 59/59 passed.
- cargo test -p renovel-sync --offline: 6/6 passed.
- cargo test -p renovel-server sync::tests:: --offline: 10/10 passed.
- cargo test -p runtime-core --test pr23_fault_matrix --test pr24_release_flow --offline: 4/4 passed.
- node --test apps/ui/test/ui-baseline.test.mjs: 32/32 passed.
- UI typecheck, contract tests, node --check and npm.cmd run build:ui: passed.
- npm.cmd run build:android:release: passed; emulator smoke passed.
- npm.cmd run build:desktop: passed; release EXE generated.
- No real Android phone was connected to ADB in this session, so physical-device preview still requires installing the APK and performing the user's final phone test.

## Blockers / Risks
- apps/server/src/lib.rs has an unrelated formatting-only unstaged change from the other window; do not stage or reset it.
- .codex/ evidence, temporary databases, generated assets and other untracked files are intentionally excluded from Git.

## Next Steps
1. Commit only the listed sync/storage/UI files plus this handoff and GIT_NOTES.md.
2. Push the commit to origin/main.
3. Install the APK on the real phone and run preview/execute once to confirm the repaired Blob recovery path against the user's physical data.
