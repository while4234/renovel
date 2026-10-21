# Project Handoff

Last updated: 2026-10-22 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: ready_to_commit

## Current Goal
修复自动/半自动流水线在并发 3、可配置重试次数下的槽位挂死、失败统计与恢复入口问题，以及 Android 重启后 Promise/对比闪退；双端打包、真实验收、提交推送。

## Completed
- 根因已在 Android 模拟器复现：生成的 StageDetailRewrite 把重试处理器命名为 `O`，覆盖 Vue 文本格式器，章节渲染时反复提交 retry_failed 并显示 `[object Promise]`；已改为独立命名并增加回归测试。
- 自动调度器已改为单 dispatcher/in-flight 模型，修复动态 progress-only 章节缺少原文、候选 DTO 未转 approved-scene、批次提前关闭、终态失败仍回队和活动槽位未排空等竞态；终态会立即 fence，重试预算耗尽后释放任务。
- 自动执行期间项目统一保持 running，三个阶段共用活动状态与失败统计；失败统计全项目刷新，章节点击不再触发重试；`retry_failed` 只重跑失败/未完成改写，`regenerate_rewrite` 才从字数分配重置整章。
- Android 最终 APK 已安装并启动到 MainActivity；Windows Release EXE/MSI/NSIS 与 Android arm64 APK 已重新构建。

## Validation
- `npm --prefix apps/ui run test:unit`: 166/166。
- `npm --prefix apps/ui run typecheck`: passed。
- `npm run test:contracts`: passed。
- Android 模拟器多章节自动模式（8 章、并发 3、重试 3）及半自动模式真实验收通过；覆盖首轮、选中失败重试、全部失败章节重试、整章重新改写、重启后对比页面，无 `[object Promise]`、无闪退、provider 并发峰值 3。
- Windows 桌面自动/半自动同样覆盖上述入口与重启对比，全部通过。
- APK v2 签名校验通过。

## Artifacts
- APK: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`
- EXE: `target/release/renovel-native.exe`
- MSI: `target/release/bundle/msi/Renovel_0.1.0_x64_en-US.msi`
- NSIS: `target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe`

## Risks / Notes
- 本次只提交流水线、进度状态和重试修复相关文件；工作树中另有未纳入本次提交的 skin/settings 改动，保持原样。
- 产物未纳入 Git，安装包路径与哈希记录在 GIT_NOTES.md。

## Next Steps
- 提交本次改动并推送 `origin/main`，核对远端 commit。
