# Project Handoff

Last updated: 2026-10-10 07:39 +0800
Project root: `D:\workspace\reNovel`
Branch: `main`
Status: fix and release handoff pushed to `origin/main`

## Current Goal

修复总结流水线被手动停止后无法修改配置、继续时重复处理已完成章节的问题；修复改写流水线停止后切换模型或模板会从第一章重跑的问题；重新打包 Windows 桌面端和 Android 端，并验证真实项目可以从断点继续完成。

## Current Position

修复提交 `494f806` 和交接提交 `ae14613` 已推送到 `origin/main`。暂停的总结运行在继续前会把遗留的 `processing/running` 记录恢复为 `queued`，因此只会从已持久化完成章节的下一章节继续；启动恢复也会清理带有停止请求的遗留运行。停止总结后，桥接层会等待项目设置锁释放，再允许模型或模板配置保存。

改写阶段使用已发布的章节修订作为持久化检查点。即使配置变更把质量标记设为 `stale`，仍保留 `current` 修订并跳过该章节；继续时只为未完成章节重新规划、生成和发布。

真实项目 `05_第081-100个章节` 已在新桌面包中点击“开始”，经历暂停/恢复后最终达到 24/24、100%、0 失败；API 查询确认运行状态为 `completed`，没有活动章节。

## Changed / Relevant Files

- `crates/storage/src/lib.rs`
- `apps/ui/src/workbench-bridge.ts`
- `apps/ui/test/workbench-execution.test.mjs`

## Validation

- `node --test apps/ui/test/workbench-execution.test.mjs`：12 passed；包含改写断点只处理下一章节、停止后配置保存等待锁释放的回归覆盖。
- `npm.cmd --prefix apps/ui run test:unit`：81 passed。
- `npm.cmd --prefix apps/ui run typecheck`：passed。
- `node scripts/run-cargo.mjs test --workspace`：workspace tests passed。
- `node scripts/run-cargo.mjs fmt --manifest-path crates/storage/Cargo.toml -- --check`：passed。
- Windows desktop installer `npm.cmd run build:desktop:installer`：passed，MSI 和 NSIS 均生成。
- Android release build `npm.cmd run build:android:release`：passed；使用项目本地 `.codex/toolchains/android-sdk/build-tools/37.0.0/apksigner.bat` 验证 v2 签名通过。
- Desktop executable: `target/release/renovel-native.exe`, SHA-256 `693B444C9AC3AB07C775E4C57E030A6C01ED809FD90388508BB8581922B53078`。
- Windows MSI: `target/release/bundle/msi/Renovel_0.1.0_x64_en-US.msi`, SHA-256 `08E5667B610D9647C71366483B13D03005293276A1740BF24896351416759458`。
- Windows NSIS: `target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe`, SHA-256 `8EA508C01E91016C2D2B5B1C7814ACD687B8A14169AEAAF8B4A2D6F032B4AADF`。
- Android arm64 APK: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`, SHA-256 `08FE6604197FA4D77EEF939EF118D3E1A7784618CEE95477C22289FB7A9C2B49`。

## Blockers / Risks

- 工作区仍有与本次修复无关的既有源文件和 `.codex/` 诊断产物修改；它们未暂存、未提交、未回滚。
- 真实运行期间原生进程曾自动重启一次；持久化的章节结果和暂停状态被恢复逻辑保留，随后继续运行成功完成全部 24 章。

## Next Steps

后续若继续开发，应先检查 `git status`，保留未提交的既有修改；若重新验证断点续跑，可复用项目 `2df4ecc7-496c-417a-8add-1ce309496e4b`，但不要把运行产物或凭据加入提交。

## Notes For Next Session

- 不要把 API Key、OAuth 凭据或 `.codex/` 运行产物加入提交。
- 当前修复提交为 `494f806 fix: recover paused summary work safely`；交接记录提交为 `ae14613`。
- Windows 安装包位于 `target/release/bundle/msi/` 和 `target/release/bundle/nsis/`；Android APK 位于 `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/`。
