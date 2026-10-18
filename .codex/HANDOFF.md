# Project Handoff

Last updated: 2026-10-18 16:10 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
完成自动模式恢复排序与三槽位事件修复后的 Android arm64 release 重建，并提交、推送当前 main 分支代码。

## Current Position
自动模式修复已在 Windows release EXE 中真实复核并保持暂停：暂停后开始直接进入 AI 改写，未先进入场景识别；并发 3 时显示 3 个进行中事件、最多 3 个排队事件。Android arm64 release APK 已重新构建并通过项目脚本校验。`origin/main` 与本地 `main` 已同步，最后一次提交为 `f106130`。

## Recent Actions
- 保留并验证 approved rewrite resume gating、候选全量拉取本地过滤、`succeeded_with_review` 恢复状态、provider 租约释放、章节 admission handoff 和 epoch owner guard。
- 执行 `npm.cmd run build:android:release`，使用项目内 Android SDK/NDK 和固定 debug signer 构建 arm64 release APK。
- APK 通过 arm64 原生库完整性校验、applicationId/网络策略校验和 APK v2 签名验证。
- 提交并推送 `ed14c59` Android 构建记录及 `f106130` handoff 收尾记录。

## Changed / Relevant Files
- `apps/ui/src/workbench-bridge.ts`: 自动恢复优先级、候选查询、provider 槽位和实时事件面板。
- `apps/ui/test/workbench-execution.test.mjs`: approved pending/review 状态、混合识别/改写优先级和三槽位回归。
- `apps/ui/test/workbench.test.mjs`: 候选查询契约回归。
- `crates/storage/src/lib.rs`: `succeeded_with_review` 恢复状态回归。
- `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`: 本次 release 构建产物（被忽略，不提交）。

## Validation
- `node --test apps/ui/test/workbench-execution.test.mjs` -> 49/49 passed。
- `node --test apps/ui/test/workbench.test.mjs` -> 52/52 passed。
- `cargo test -p renovel-storage --lib` -> 52/52 passed。
- `npm.cmd run build:android:release` -> passed。
- APK size -> 31,366,562 bytes。
- APK SHA-256 -> `DB2E9D9A0749EADFE9F3F36AA948D868D72E4B87621F2F56752BE893C0524E01`。
- arm64 native library -> 29,102,688 bytes; SHA-256 `684EF31EE95F5310A83490B57D33E9808620E33F434D6C94C4FED761BDF0C176`。
- `apksigner verify --verbose --print-certs` -> v2 true; signer certificate SHA-256 `9BD96C4A9F3540C540E7049B98F6D49DBE4644EC97F1FFC241F299074B819FB7`。
- `git ls-remote origin refs/heads/main` -> `f106130`。
- `git rev-list --left-right --count origin/main...HEAD` -> `0 0`。

## Blockers / Risks
- 中转站人为构造的 provider 失败仍是外部依赖；Android 构建本身通过。
- APK、target、dist 和 `.codex` 临时验收文件保持未跟踪/忽略，不纳入 Git。

## Next Steps
1. 后续如需发布，可从已推送的 `main` 构建 Android release。
2. Android APK 产物位于被忽略的本地构建目录，不随 Git 提交。

## Notes For Next Session
- 右下角“开始/暂停”是自动流水线入口；章节内“开始改写”是单章节独立入口。
- Android release 构建使用 `npm.cmd run build:android:release`，脚本会检查固定签名、原生库大小、APK manifest 和 v2 签名。