# Project Handoff

Last updated: 2026-10-13 13:05 Asia/Shanghai
Project root: D:\\workspace\\reNovel
Branch: main
Status: done

## Current Goal

修复自动模式下总结、场景识别和改写共用并发池时的提前结束、重试不回队和改写独占槽位问题，确保后台仍有任务时暂停按钮保持可用，并完成 Android/桌面重新打包。

## Current Position

实现已提交为 `10c2b22`（`fix: fence automatic rewrite task duplication`），文档与验收记录已随 `d4b1d18` 推送到 `origin/main`。自动调度现在要求每章总结和场景识别都持久完成后才接受已发布改写检查点；同一项目的改写、识别、总结共享并发池，预留就绪的非改写槽位；改写批次中的单章结束会立即释放槽位并唤醒调度器；到期的总结/识别重试会真正重新入队。旧版活动任务行按 operation+chapter 去重。

## Recent Actions

- 添加自动重试、跨阶段并发、已发布检查点和调度唤醒回归测试。
- UI 重新构建，桌面 release 构建成功。
- Android arm64 release APK 构建成功并通过 `apksigner` v2 校验。
- 严格 release bundle 已生成到 `artifacts/private/renovel-0.1.0`。
- 已确认根因是改写优先批次占满共享槽位、批内单章结束不释放槽位、错误重试只登记时间未重新派发，以及已发布改写绕过总结/识别状态检查。

## Changed / Relevant Files

- `apps/ui/src/workbench-bridge.ts`: 自动模式调度、重试和终态判定。
- `apps/ui/test/workbench-execution.test.mjs`: 自动模式行为回归测试。
- `apps/ui/test/workbench.test.mjs`: 活动任务去重和调度契约测试。
- `scripts/patch-legacy-progress.mjs`: 旧版活动任务去重补丁迁移。
- `apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js`: 已生成的旧版活动任务去重资产。

## Validation

- `npm.cmd run test:unit` -> Rust workspace 全部测试通过，UI 119/119 通过。
- `npm.cmd run lint`、`npm.cmd run typecheck` -> 通过。
- `npm.cmd run build` -> 通过。
- `npm.cmd run build:desktop` -> 通过；`target/release/renovel-native.exe` SHA-256 `FBBC580C9349EB6523AD3774A90F07DBD560B569DCC48A6C27E2DCEB498896F9`。
- `npm.cmd run build:android:release` -> 通过；`apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk` SHA-256 `4634778C1E1E9A5947D46CE1C530F7516D5CFA47D96B05294821D9F221B18A79`。
- `npm.cmd run release:check -- --strict` -> 通过，最终 source commit `d4b1d18871ac6bdcd0687ce3b419a90b930d5e84`；Windows/Android 产物分别为上面的 `FBBC...` 与 `463477...` hash。

## Blockers / Risks

- none

## Next Steps

1. 如需真实设备验收，安装上述 APK 后复测配置 5 并发的失败/重试场景。

## Notes For Next Session

- 工作树仍有大量既存 `.codex/` 本地诊断文件；不要将它们加入提交。
- `target/release/renovel-native.exe` 运行时会锁住桌面构建文件，重新构建前先结束精确的 `renovel-native.exe` 进程。
