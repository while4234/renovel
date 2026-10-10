# Project Handoff

Last updated: 2026-10-11 08:25 +0800
Project root: `D:\workspace\reNovel`
Branch: `main`

## Current Goal

完成场景识别到改写的确定性字数分配，并让模型或质量配置切换保留旧质量结果、同时标记配置已变化；重建 Windows/Android 产物，用上传的章节做真实 PC 验收，再提交并推送。

## Current Position

实现已完成，核心变更已提交为 `616421d`，legacy UI 资源配套修复已提交为 `dfeb2c7`，最终交接记录为 `e1861a0`，均已推送到 `origin/main`。数据库 schema 已升至 17。改写 revision 保留发布时的 `quality_status`，新增 `quality_config_changed` 和 `quality_config_change_reason`；旧版本把 `stale` 混作配置失效的迁移逻辑会从不可变 patch set 恢复真实质量状态。配置变更只标记新鲜度，不覆盖当前正文、指针或 `too_short`。

## Implemented Behavior

- 场景识别继续保留原始场景证据和窗口边界；重叠窗口才合并，直接相邻窗口由分组阶段决定是否合并。
- 字数预算由本地 source-bound planner 按与质量门一致的非空白 grapheme 数分配，使用最大余数法，保证每个可执行窗口为正且总和精确等于章节目标。模型只决定相邻/重叠窗口分组，返回的数字预算会被程序重新绑定到 planner 预算。
- `too_short` 是已发布正文的质量警告，仍可见、可恢复、可重试；质量配置变化显示为独立标记，不再把旧结果变成隐藏的 `stale`。
- 服务端 read model、legacy bridge、章节列表、统计和历史版本均展示旧质量状态及配置变化原因。

## Validation

- `npm.cmd run test:contracts` passed。
- `npm.cmd run lint` passed。
- `npm.cmd run test:unit` passed：Rust workspace 全部通过，UI 88/88 通过。
- `cargo fmt --all -- --check`、`git diff --check` passed。
- `npm.cmd run build:ui`、`npm.cmd run build:desktop`、`npm.cmd run build:android:release` passed。
- `npm.cmd run release:check -- --strict` passed。
- Android APK 经 `apksigner` 验证 v2 签名有效。

## Release Artifacts

- Windows: `target/release/renovel-native.exe`, SHA-256 `9D6A550C136629602F0F34AE77EEE8CEC642127465E1E982AA81EAED457738FF`。
- Android arm64: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`, SHA-256 `5EBCD641B7E7EF9EA6866C142E58C25441910E9B53061C6C0458AC6A3B89A6A2`。

## Real Acceptance Evidence

- 使用 `诡案组_004.txt` 在新构建 Windows 程序上完成拆分、总结、识别、字数规划和改写；项目 ID 为 `8207917d-1769-49ed-a021-a280fc1bedf8`，输入文件 SHA-256 为 `cea627a03d9bf296477227f382d49947429f0e48423b27ae5ba08054afb9f515`。
- 5 个章节首次改写均发布为 `too_short`。切换改写模型后，5 个章节仍保留 `qualityStatus=too_short`，同时变为 `qualityConfigChanged=true`，正文长度和当前指针未被覆盖；阶段事件包含质量警告。
- 完整 provider 提示词、模型响应和处理结果保存在本地 `.codex/pc-quality-acceptance-provider.log` 与 `.codex/pc-quality-acceptance-result.json`，仅作验收证据，不纳入 Git。

## Next Steps

1. 后续若继续开发，先读取本交接记录并从 origin/main 继续。
2. 保留本地验收证据供复核，不要把 .codex/ 诊断资料加入提交。

## Risks / Notes

- `.codex/`、构建目录、上传源文件和诊断截图均不纳入提交。
- 当前 provider 日志中的中文在部分 PowerShell 输出中可能显示为乱码；验收 JSON、数据库字段和 UTF-8 文件内容均已按程序结果校验。





