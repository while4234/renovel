# Project Handoff

Last updated: 2026-10-12
Project root: D:\workspace\reNovel
Branch: main

## Current Goal

修复自动模式和半自动模式点击暂停后仍显示执行中、后台模型请求继续占用项目锁、项目设置无法立即编辑的问题；使用 008（Android）和 009（Windows）真实验收后提交并推送。

## Current Position

实现和双端真实验收已完成，修复已提交为 `8abdad0`，待推送到 `origin/main`。暂停现在会取消运行中的服务商请求，在持久化状态变为 paused 后立即清理前端执行状态、活动日志和运行项目集合；迟到的进度事件会被项目级取消栅栏丢弃。项目编辑对话框跟随取消状态解锁，暂停后可保存并发数、重试数和模型设置，重新开始仍可运行。

## Changed / Relevant Files

- `crates/application/src/summary.rs`: 为总结模型请求接入 `CancellationToken`，停止时取消在途调用并释放项目操作锁。
- `apps/server/src/lib.rs`: 将服务商请求的取消令牌传入 provider client，并把取消映射为停止结果。
- `apps/ui/src/workbench-bridge.ts`: 停止后立即发布 paused/清空活动日志/取消事件，并过滤迟到事件；开始新运行时撤销取消栅栏。
- `apps/ui/public/workbench/assets/ProjectEditDialog-HBPVTwhR.js`, `scripts/patch-legacy-modes.mjs`: 项目设置锁改为跟随流水线运行集合，取消后立即可编辑。
- `apps/ui/test/workbench.test.mjs`: 覆盖暂停后状态清理、设置解锁和迟到事件过滤。

与本次功能无关的局域网同步改动仍留在工作区未提交，不能加入本次提交：`apps/server/src/sync.rs`、`apps/ui/public/workbench/sync-center.js`、`apps/ui/public/workbench/mobile.css`、`apps/ui/test/ui-baseline.test.mjs`、`crates/storage/src/lib.rs`、`docs/adr/0008-lan-sync.md`、`docs/platform/android-lan-sync.md`。

## Validation

- `cargo fmt --all -- --check` 通过。
- `cargo test --workspace --offline --no-fail-fast` 通过；本次取消回归测试 `stopping_an_inflight_model_cancels_the_call_and_releases_the_lock` 通过。
- `npm.cmd --prefix apps/ui run typecheck` 通过；UI 单元测试 104/104 通过；`npm.cmd run build:ui` 通过。
- `npm.cmd run build:desktop` 通过。Windows 可执行文件 `target/release/renovel-native.exe` SHA-256 `65A88DED255CDEC93B0C709BC6067060247CE437E1BA502E84BA513017630A97`。
- `npm.cmd run build:android:release` 通过，arm64 release APK v2 签名校验通过；APK SHA-256 `BCC53DAD1EE9F000E4DC6E8C6711C6E073EC255DC78469A82257DFBEDCE3B0EF`。
- 为 emulator-5554 的真实 Android 验收另构建并安装 debug APK；debug APK v2 签名校验通过，SHA-256 `04E9D5707E0FFA5386C8367B498A43724634EE39C1113C07B526865C3302C00F`。

## Real Acceptance

- Windows 使用 `诡案组_009.txt`（75,443 bytes，SHA-256 `40c7229267f4968727219e6bb4a8afdff86a0aa30531206e689de2719230bfe6`）：观察到在途 provider 请求后取消耗时约 0.36 秒，run 状态为 `paused`；暂停后设置保存成功，项目编辑可打开且未锁定，重新开始观察到运行状态。
- Android 使用 `诡案组_008.txt`（88,301 bytes，SHA-256 `894b4460574c909d5d29de943a86c1cf21aa9bc3f6a334bd06f44570e1a17ae4`）：在 API 37 emulator-5554 上用 debug APK 和本地可达的确定性 provider 完成验收；取消耗时约 2.548 秒，run 状态为 `paused`；设置保存成功，项目编辑可打开且未锁定，重新开始观察到运行状态。
- 两端暂停后的事件均包含空的活动任务日志和 `pipeline-cancelled`，说明底部执行状态已清除。测试脚本及运行产物保留在未跟踪的 `.codex/` 下，不纳入提交。

## Blockers / Risks

- 构建仅有既有未使用函数警告，不影响测试或运行。
- release APK 的网络安全策略不允许直接访问 emulator host alias；Android 真实验收使用 debug APK 配合 `adb reverse` 连接本地 mock provider，这是测试通道限制，不是暂停逻辑限制。
- 工作区仍有未提交的局域网同步改动和本地诊断文件；提交时只显式暂存本次暂停修复、handoff 与 Git 记录。

## Next Steps

1. 推送提交 `8abdad0` 到 `origin/main`。
2. 确认远端提交和工作区中无误加入的同步改动。

\n
