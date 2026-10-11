# Project Handoff

Last updated: 2026-10-12 00:20 +0800
Project root: D:\workspace\reNovel
Branch: main

## Current Goal

修复半自动模式在长篇总结/场景识别中的阶段边界、恢复、重试统计和网络失败处理；重新构建 Windows 桌面端与 Android arm64 release，并用现有 299 章半自动项目完成总结和识别验收。

## Current Position

代码已提交到 `main`。现有项目 `23dd123b-4f50-413e-b5b9-f4ac55cbd9e6` 的 299 章总结已完成 299/299，半自动模式停在总结审核边界，用户点击继续后才启动识别。最终桌面包恢复识别后，当前识别 299/299 成功，失败 0，排队 0，运行状态 `completed`，持久化工作台阶段为 `identification`；界面显示独立的“识别统计”和“开始/继续”控制。

## Recent Actions

- 分离总结与识别的进度、失败详情、重试请求和统计标题；识别失败重试携带 `identificationOnly`，总结重试不再吞掉识别错误。
- 半自动总结完成只停在阶段 2；显式 Continue 才启动阶段 3。Continue 立即切换到识别界面，后台任务异步运行，避免没有开始按钮或界面长期停在总结阶段。
- 为长任务增加阶段感知的等待、持久化阶段检查点、暂停恢复和服务商错误退避；GET 轮询可重试，带副作用的 `/process` 不盲目重试，避免 `Failed to fetch` 连接中断时重复提交。
- 用现有项目完成 PC 长篇验收：299 章总结成功；识别曾安全暂停于 165/299，最终桌面包恢复后继续并完成 299/299。

## Changed / Relevant Files

- `apps/ui/src/workbench-bridge.ts`: 阶段边界、识别/总结独立重试、轮询和网络退避。
- `scripts/patch-legacy-progress.mjs`, `apps/ui/public/workbench/assets/Progress-DLX7DR-T.js`: 旧版工作台识别统计、Continue/Start 控制和失败章节展示。
- `apps/server/src/lib.rs`, `crates/domain/src/lib.rs`, `crates/storage/src/lib.rs`, `crates/storage/src/workbench.rs`, `crates/storage/src/sync_package.rs`: 阶段状态、检查点、工作区读模型和同步数据。
- `apps/ui/test/workbench-execution.test.mjs`, `apps/ui/test/workbench.test.mjs`: 阶段边界、恢复、重试和 UI 回归测试。

## Validation

- `npm.cmd --prefix apps/ui run typecheck` 通过。
- `npm.cmd --prefix apps/ui run test:unit` 通过，103/103。
- `cargo test --workspace --no-fail-fast --offline` 通过；`cargo fmt --all -- --check` 通过；`git diff --check` 通过。
- `npm.cmd run build:desktop` 通过。Windows 包：`target/release/renovel-native.exe`，SHA-256 `97B36E3DB85FF6775772B4157CA673FA4A26D20E16B86A21ED385A8EBE4423CC`。
- `npm.cmd run build:android:release` 通过，APK v2 签名校验通过。Android arm64 包：`apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`，SHA-256 `EEA5ACB01949490FED21DCF9F2F347E06F3B549ED6CA171ACEC991E92496940B`。
- `npm.cmd run release:check -- --strict` 通过。

## Blockers / Risks

- 编译器仍报告现有的未使用函数/关联函数警告，不影响构建或测试。
- `.codex` 诊断、构建输出、设备数据和本地小说文件保持未跟踪，不得加入提交。

## Next Steps

1. 复核跟踪文件差异，保持诊断与凭据未提交。
2. 提交当前 handoff 和验证记录；除非用户另行要求，不推送远端。
