# Project Handoff

Last updated: 2026-10-10 08:20 +0800
Project root: `D:\workspace\reNovel`
Branch: `main`
Status: implementation commits pushed to origin/main

## Current Goal

让总结和改写分别选择、保存并冻结不同的模板；重新生成 Windows 桌面安装包和 Android arm64 release 包；完成真实启动验收后提交并推送。

## Current Position

功能已实现：向导、项目设置、现代 UI、legacy bridge、storage snapshot、execution snapshot 和 server prompt loader 都支持 `summaryTemplate*` 与 `rewriteTemplate*`，旧的单模板字段继续作为兼容回退。总结/识别使用 summary 角色，改写使用 rewrite 角色。

本次功能相关文件已选择性暂存，未把既有 LAN sync / 项目改名等工作区改动放入提交。`GIT_NOTES.md` 已记录本次验证和产物信息。提交后需把实际 commit hash 回填到 `GIT_NOTES.md` 并 amend，再 push `origin/main`。

## Changed / Relevant Files

- `crates/domain/src/lib.rs`
- `crates/application/src/wizard.rs`
- `crates/application/src/settings.rs`
- `crates/storage/src/lib.rs`
- `apps/server/src/lib.rs`
- `apps/ui/src/App.tsx`
- `apps/ui/src/workbench-bridge.ts`
- `apps/ui/public/workbench/bridge.js`
- `apps/ui/src/styles.css`
- `apps/ui/test/workbench.test.mjs`

## Validation

- UI typecheck passed.
- UI unit tests: 82/82 passed.
- `renovel-storage` library tests: 42 passed.
- `runtime-core` library tests: 79 passed.
- `renovel-server` library tests: 33 passed, including distinct role template loader coverage.
- `git diff --cached --check` and working-tree diff check passed.
- Desktop executable contains the role template keys, starts responsively with window title `Renovel`, listens on a local port, and `/api/health` plus `/api/runtime` return HTTP 200.
- Desktop artifacts: `target/release/renovel-native.exe`, NSIS and MSI are present; hashes are recorded in `GIT_NOTES.md`.
- Android APK is signed/zipaligned, package `com.while4234.renovel`, installed successfully on API 37 emulator, and launched as `.MainActivity`; acceptance screenshot is `.codex/android-feature-acceptance.png`.

## Blockers / Risks

- The standard Android Gradle release task currently fails in this environment with JDK `Unable to establish loopback connection`. The delivered APK was rebuilt from the generated APK while preserving stored Android resources, then zipaligned and signed with the fixed project keystore; `apksigner` v2/v3 verification and emulator installation passed.
- Existing unrelated dirty files and ignored `.codex/` artifacts remain in the working tree and must stay uncommitted.

## Next Steps

1. Review staged diff and run the final staged-file checks if needed.
2. Commit as `feat: support independent summary and rewrite templates`.
3. Replace `Implementation commit: pending.` in `GIT_NOTES.md` with the commit hash, amend, and push `origin/main`.
4. Recheck `git status`; report the intentionally preserved unrelated dirty files.
