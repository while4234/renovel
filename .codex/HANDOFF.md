# Project Handoff

Last updated: 2026-10-10 +0800
Project root: `D:\workspace\reNovel`
Branch: `main`
Status: project rename fix and release acceptance complete; implementation and documentation commits pushed to origin/main

## Current Goal

修复项目编辑后名称未保存的问题，使用真实 Windows 桌面项目验收，重新生成 Windows 安装包与 Android ARM64 release APK，并提交推送代码。

## Current Position

Legacy 编辑对话框已发送 name，但 workbench bridge 只写 project settings，未更新 project row。现在新增带 expectedRevision 的 PUT /api/projects/{id}，使用现有 storage CAS 更新名称；bridge 保存设置后保存名称，再读取新的 workspace DTO。

Android 发布脚本补上固定 NDK AArch64 C/C++ 编译器、归档器和 linker 环境变量。标准 Tauri Android release 流程已完整成功，未依赖 APK 手工重封装。

## Changed / Relevant Files

- `apps/server/src/lib.rs`: rename route, name validation, persistence/CAS regression test.
- `apps/ui/src/workbench-bridge.ts`: persist edited project name before returning refreshed DTO.
- `apps/ui/test/workbench-execution.test.mjs`: functional rename regression.
- `apps/ui/test/ui-baseline.test.mjs`: existing template assertion aligned with the committed role template fields.
- `scripts/android-build.mjs`: project NDK compiler/linker configuration.
- `GIT_NOTES.md`: validation and release artifact hashes.

## Validation

- UI unit tests: 82/82 passed; UI production build passed.
- Server rename HTTP/CAS test passed; stale revision returns 409.
- Cargo check for server/runtime-core, targeted storage lock test, workspace Rust format check, and diff check passed.
- Real Windows release executable: selected existing test project real_acceptance_22e47b3498, edited to desktop_rename_acceptance_20261010, saved via the dialog, confirmed list/detail update, reloaded project page, confirmed new name remains. Bridge DTO revision is 2. Screenshot: `.codex/desktop-name-acceptance.png`.
- Windows MSI and NSIS release builds passed; artifacts and SHA-256 are recorded in GIT_NOTES.md.
- Standard Android release build passed after NDK environment repair; APK signature v2 verification passed. APK SHA-256: A256D7CAD81F3B5A587E792F3003C13BFC459ED8DD88C15DCAE29BAE78EA8A75.

## Blockers / Risks

- No blocker for this request.
- Existing LAN sync changes and untracked local diagnostics remain in the shared worktree; do not stage them for this fix.
- Prior independent summary/rewrite template implementation 9a5b3ce is already on origin/main.

## Next Steps

1. Commit only rename/build changes and required notes.
2. Record the implementation commit, push origin/main, and verify remote head.


