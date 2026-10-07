# Project Handoff

Last updated: 2026-10-07 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: ready for handoff

## Current Goal
修复模板库因单个缺失 blob 导致桌面/移动端显示为空和配置迁移失败的问题；删除桌面端重复模板；重新打包并核验桌面端与 Android 包，同时保留既有合并阅读器和三设备移动适配。

## Current Position
已完成。模板目录接口现在逐行容错，坏模板仍以不可用元数据返回，不会清空健康模板；共享 workbench bridge 对缺失文档提供可删除的空内容占位，禁止误保存，并在配置导出时跳过坏模板。桌面持久数据已通过 Computer Use 删除 10 个重复副本，界面与数据库均剩 4 个模板。

## Recent Actions
- `apps/server/src/lib.rs`：新增不可用模板元数据和缺失 blob 回归测试。
- `apps/ui/src/workbench-bridge.ts`：模板列表、选择、配置导出对缺失文档容错；占位模板保留 ID/名称/修订但不伪造 Prompt，禁止保存。
- `apps/ui/test/ui-baseline.test.mjs`：增加跨桌面/Android 共用 bridge 的容错断言。
- Computer Use：桌面端导入配置成功后删除 10 个重复模板；最终界面显示 `共 4 个模板`，保留通用GPT、通用Gemini、通用NSFW-GPT-max-异性配对 (2)、通用NSFW-GPT-强化场景识别。

## Validation
- `npm.cmd --prefix apps/ui run test:unit`：57/57 passed。
- `npm.cmd run typecheck`、`npm.cmd run lint:rust`、`node --check apps/ui/public/workbench/bridge.js`、`git diff --check` passed。
- `cargo test -p renovel-server template_catalog_survives_a_missing_document_blob` passed；测试实际删除临时 blob 并确认 `/api/templates` 仍返回健康和坏模板行。
- `npm.cmd run build:desktop` passed；最终桌面包：`target/release/renovel-native.exe`，SHA-256 `7C2C2D8D7F97AD256D9C647DD4C6178433C335859030106D9F3652CEC0953023`。
- `npm.cmd run build:android:release` passed；最终 Android arm64 Release APK：`apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`，SHA-256 `4D02505F3D24313093889B0343BFB971569DA711E32541DB27A790AD2DB77AE8`，APK v2 签名验证通过。
- 最终桌面包通过 Computer Use 启动并截图核验模板页显示 `共 4 个模板`。
- 既有 Android/桌面合并阅读器真实验收截图仍保留在 `.codex/`，移动端代码路径与桌面共享同一 bridge；本轮没有活动 Android 设备可重新安装 APK。

## Blockers / Risks
- 当前活动 Android ADB 设备为空，因此本轮只重新构建并通过共享 bridge、静态 UI 回归和既有移动端真实验收证据确认移动端不会走旧的“整表失败”路径；APK 本身已完成签名校验。
- `.codex/` 下运行数据库、脚本、APK 检查和截图均为未跟踪验收产物，不得提交；不记录密码、密钥或 Prompt 原文。

## Next Steps
- 提交本次 3 个源码/测试文件和 handoff/GIT_NOTES 更新。
- 后续移动端界面修改继续同时检查 vivo X90 Pro、iPhone 18 Pro、iPhone 18 Pro Max 参考尺寸。
