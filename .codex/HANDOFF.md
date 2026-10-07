# Project Handoff

Last updated: 2026-10-07 22:53 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: done

## Current Goal

完成强化 NSFW 场景识别模板交付、清理重复模板和本轮测试工程，并重新打包 Android Release。

## Current Position

已完成。全局召回与去重协议只保留在强化模板 `systemPrompt` 末尾，分类条件不再复制 v1–v5 全局块；revision 9 的模板名已统一为“通用NSFW-GPT”。后端按同一段落窗口保留最具体分类，独立回档/回忆/事后窗口仍分开。应用内目前只保留三份最终模板，测试工程已删除。

## Changed / Relevant Files

- `apps/server/src/lib.rs`: 识别任务追加当前 `scenes + 段落锚点` 输出契约，覆盖旧模板字段协议。
- `crates/application/src/summary.rs`: 按段落窗口去重并按分类具体性择优，附单元测试。
- `scripts/update-strengthened-template-recall.py`: 将强化规则移到系统提示末尾，支持 `RENOVEL_API_BASE`，导出模板名统一。
- `scripts/export-four-templates.py`: 导出最终三份模板。
- `模板/通用GPT.json`, `模板/通用Gemini.json`, `模板/通用NSFW-GPT.json`: 最终交付文件；模板目录不再包含其他文件。

## Validation

- revision 8 真实工程快照使用 `openai-codex-oauth:gpt-5.6-sol`：第 15 章 2 个独立窗口，第 16 章 2 个独立窗口，0 个重复锚点，两个章节均 `summary/identification succeeded`；revision 9 仅统一模板名称。
- 旧高召回结果曾出现 72 条候选但仅 57 个唯一窗口；当前后端去重单元测试通过。
- `cargo test -p runtime-core duplicate_scene_windows_keep_the_most_specific_category -- --nocapture` -> passed。
- `cargo test -p renovel-server identification_prompt -- --nocapture` -> 2 passed。
- `cargo fmt --all` 和 `git diff --check` -> passed。
- `npm run build:desktop` -> passed；桌面二进制为 `target/release/renovel-native.exe`。
- Android Release APK 已有先前验收产物：`apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`，之前已通过签名校验。

## Cleanup

已通过本地 API 删除四个本轮验收工程：part01 宽召回、默认成年、协议修复，以及 part02 协议修复；保留用户原有的 `gaz`、`test`。应用内软删除了三个重复模板：异性配对、极高召回 v2、极高召回 v2.1。模板目录已删除 `test.txt`，只保留三份最终 JSON。

## Blockers / Risks

- 无代码阻塞。模型调用耗时受 AI2API 影响，但真实定向验收已完成。桌面 EXE 的生成时间晚于核心源码修改时间，无需重复打包。
- `.codex/` 下运行时数据库、截图、日志和 APK 检查文件均未纳入提交。

## Next Steps

用户可直接使用 `模板` 目录三份 JSON；移动端导入时确认选择 revision 9 的“通用NSFW-GPT”。桌面产物为 `target/release/renovel-native.exe`；最新 Android arm64 Release APK 为 `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`，SHA-256 `5022DE8A6C0F7C48FA17C225E3A35E12ABFD07E5C1839DD69526A8D564DF265A`。
