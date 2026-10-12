# Project Handoff

Last updated: 2026-10-12
Project root: D:\workspace\reNovel
Branch: main

## Current Goal

修复 reNovel 电脑端与 Android 端局域网同步：配对后保留配对码并持久化可信设备，支持撤销后重新配对；项目预览只显示两端当前存在且目标方向确实需要覆盖的项目，并允许逐项选择；删除项目不保留可恢复的同步墓碑。完成双端真实配对和双向数据同步后提交并推送。

## Current Position

实现已完成，双端真实验收通过，已提交本次局域网同步修复，待推送到 `origin/main`。历史项目墓碑会在同步目录刷新时清理；本地删除和远端删除项目都会从同步目录移除，不会重新生成项目墓碑或恢复入口。工程模板和模型的既有删除历史仍按原协议保留。

## Changed / Relevant Files

- `apps/server/src/sync.rs`: 可信设备显式选择与配对恢复；预览过滤已删除项目、按方向只保留可执行项目；执行校验同样过滤项目删除动作；新增多设备和方向过滤测试。
- `crates/storage/src/lib.rs`: 增加可信设备恢复；项目删除改为硬删除同步目录和链接；导入项目删除不记录墓碑；刷新目录清理旧项目墓碑；新增项目删除目录回归测试。
- `apps/ui/public/workbench/sync-center.js`, `apps/ui/public/workbench/mobile.css`: 可信设备选择记忆、配对码保留、计划逐项复选和空选择保护。
- `apps/ui/test/ui-baseline.test.mjs`: 覆盖设备选择、项目选择和空选择提示。
- `docs/adr/0008-lan-sync.md`, `docs/platform/android-lan-sync.md`: 记录硬删除、方向过滤、逐项选择和重新配对行为。

与本次功能无关的既有工作区修改及 `.codex/` 诊断产物未加入提交。

## Validation

- `cargo fmt --all -- --check` 通过；`git diff --check` 通过。
- `cargo test -p renovel-storage deleting_project_removes_sync_catalog_entry` 通过。
- `cargo test -p renovel-server sync::tests::two_native_hosts_pair_and_sync_both_directions -- --nocapture` 通过；错误配对码回归路径也按预期报错。
- `cargo test -p renovel-server project_preview_keeps_only_directional_live_items` 通过。
- `npm.cmd --prefix apps/ui run typecheck` 通过；UI 单元测试 104/104 通过；`node --check apps/ui/public/workbench/sync-center.js` 通过。
- `npm.cmd run build:ui`、`npm.cmd run build:desktop`、Android debug 构建均通过；Android x86_64 debug APK 已安装到 emulator-5554。

## Real Acceptance

- 电脑端等待连接、Android 端输入电脑地址/端口/配对码，配对成功；Android 端可信设备列表显示电脑端，电脑端可信设备可选择，配对码保留。
- 电脑端发送到 Android：预览只列当前项目，取消勾选 4 项只保留 1 项后执行；结果为发送 1、接收 1、错误 0。
- Android 端发送到电脑：预览得到 19 个方向候选，选择单个 `安卓自动模式_第63至73章_Mock3验收` 执行；结果为发送 1、接收 1、错误 0，电脑端项目列表出现该项目。
- 电脑端和 Android 端均验证了对端设备重新配对及可信通道连接；配对码过期后可使用已选择可信设备通道。

## Blockers / Risks

- 构建仅有既有未使用函数警告。
- 真实验收使用本地 Android emulator 与 `adb reverse` 代替实体手机 Wi-Fi 路由，覆盖了相同 TCP/Noise/配对/同步协议路径。
- 工作区存在大量未跟踪 `.codex/` 诊断产物和与本次无关的既有修改，提交必须显式指定文件。

## Next Steps

1. 推送本次同步修复提交到 `origin/main`。
2. 检查远端和工作区状态。
