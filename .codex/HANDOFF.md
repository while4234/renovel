# Project Handoff

Last updated: 2026-10-03 13:08 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: final PC build running; awaiting user acceptance

## Current Goal
修复点击“开始总结”无反应、失败信息一闪而过、不同工程状态串线，并让 PC/Android 使用稳定的持久化数据库与最新工作台资源。

## Current Position
前端工作台已按 `projectId` 隔离运行状态、活动章节和错误；`start_pipeline` 会识别失败 DTO，工程错误会保留到重试或关闭。章节读取始终传递工程 ID；旧调用在章节 ID 跨工程重复时明确报错，不会随机读错工程。静态 workbench 资源已同步 cache-bust。

PC 端此前失败的真实原因是 SQLite 返回 `database disk image is malformed`，发生在创建总结运行之前，因此没有进入模型调用。已停止旧进程，用 SQLite 官方恢复工具从原库恢复出可校验副本；原库及验证期间副本留在用户应用数据目录中作为备份。恢复后 API 健康、项目/模型/模板读取和总结运行创建均成功；一次受控 API 烟测实际触发了模型处理，随后已清理并重新安装烟测前的干净恢复副本。最终 PC EXE 已启动运行，等待用户点击开始验收。

模板软删除、项目跨重启持久化、SQLite `synchronous=FULL` 和单实例锁竞态修复已在历史提交中完成。用户选择不恢复旧模板/模型内容；当前数据库只保留恢复库中的现有记录，后续可由用户重新配置。

## Changed / Relevant Files
- `apps/ui/src/workbench-bridge.ts`: 工程级章节映射与歧义保护。
- `apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js`: 工程级运行/错误状态，失败 DTO 不再被当成成功。
- `apps/ui/public/workbench/assets/project-CxYZdS6r.js`: 刷新项目时保留本地错误，直到重试/关闭。
- `apps/ui/public/workbench/assets/Progress-DLX7DR-T.js`: 章节 API 调用带 `projectId`。
- `apps/ui/public/workbench/index.html`, `apps/ui/src/workbench-frontend.tsx`: 静态资源缓存版本更新。
- `apps/ui/test/ui-baseline.test.mjs`: 跨工程、失败持久化和 projectId 断言。
- `crates/storage/src/lib.rs`, `crates/templates/src/lib.rs`: 重启持久化、软删除模板和 SQLite durability。
- `apps/native/src-tauri/src/host.rs`: 保留单实例锁路径，避免旧/新进程竞态。
- `rust-toolchain.toml`: 使用已安装且包含 Cargo 的 stable toolchain。

## Validation
- UI typecheck、静态 bundle `node --check`、UI 单元测试 **19/19**、contracts 检查通过。
- Rust fmt check 通过；storage **34/34**、templates **11/11**、server **16/16**、native instance-lock 测试通过。
- 恢复数据库 `PRAGMA integrity_check` 和 `quick_check` 均为 `ok`；PC `/api/health` 返回正常；总结运行创建接口返回 201，受控处理实际完成了若干章节后可停止。
- Windows EXE：`target/release/renovel-native.exe`，SHA-256 `D5D1CAA73D3D189221369164C1EAEB4FA25FA11B9B3320DC2DFE8C9E27B040E9`；当前已启动。
- Android arm64 debug APK：`apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/debug/app-arm64-debug.apk`，SHA-256 `39CF79BBC7FE3AEC5D9FE97A5725529BA0EABCCA376925AD214572E0E4105523`。已安装到 `emulator-5554`，启动、`RUNNING_LOW`、强停后重启通过，近期日志无崩溃标记。
- 标准 Tauri Android wrapper 的 Windows symlink 限制仍存在；本次交付使用直接 Gradle arm64 APK。

## Next Steps
用户在当前已启动的 PC 窗口点击“开始总结”验收；若模型提供方本身不可达，界面会保留具体工程错误而不会闪回成 0/10。
