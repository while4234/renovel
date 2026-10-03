# Project Handoff

Last updated: 2026-10-03 08:25 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: feature implementation and Windows/Android packaging are committed locally as `1d71256` (plus its parent `0a843ef`); no push has been performed.

## Current Goal
完成 RENovel 独立工作台的模型配置修复：Anthropic 显示为 `Custom (Anthropic Compatible)`，模型列表与连接测试直接使用当前未保存表单；功能同时覆盖 Windows 和 Android，并记录为长期跨平台交付规则。

## Current Position
当前运行入口是 `workbench-*` 与 `public/workbench`；旧 `fleshout` 文件是项目初期参考资产，已按独立化重命名/移除，不应恢复。共享 server preview API 与 workbench bridge 同时被 Windows/Android 原生宿主使用。Windows EXE 与 Android arm64 debug APK 均已重建，APK 已安装并启动于 `emulator-5554`。

## Recent Actions
- 将移动兼容层与入口资源迁移到 `public/workbench`，保留 Android 20:9 路由可达性和安全区布局。
- 在 `apps/server/src/lib.rs` 增加不落库的 `/api/models/preview/info` 与 `/api/models/preview/test`；临时 API key 使用临时凭据并在请求结束后清理。
- 在 `apps/ui/src/workbench-bridge.ts` 让获取列表/测试优先使用已保存模型，否则直接提交当前表单，并自动关联已保存的 opaque credential ref。
- 增加 `public/workbench/provider-labels.js`，只替换显示文案，不改变内部 `anthropic`/`anthropic_messages` 协议值。
- 记录跨平台规则：任何功能修改必须同步验证并打包 Windows 与 Android；未完成其中一端不得宣称交付完成。
- 保留并验证独立文本分割器的重复标题/站点噪声覆盖；`renovel-text` 25/25 测试通过。

## Changed / Relevant Files
- `apps/ui/public/workbench/mobile.css`: Android/narrow viewport 兼容层。
- `apps/ui/public/workbench/index.html`: workbench 入口及兼容层/文案脚本。
- `apps/ui/public/workbench/provider-labels.js`: Anthropic 兼容自定义服务商显示文案。
- `apps/ui/src/workbench-bridge.ts`: 当前表单模型预览/测试桥接。
- `apps/server/src/lib.rs`: 共享 preview API 和临时凭据生命周期。
- `apps/ui/test/ui-baseline.test.mjs`: 移动导航回归断言。
- `artifacts/private/mobile-ui-20261003/`: 本地模拟器截图与运行证据，不提交。

## Validation
- `npm.cmd --prefix apps/ui run typecheck` -> passed.
- `npm.cmd --prefix apps/ui run test:unit` -> 12/12 passed.
- `npm.cmd run build:ui` -> passed; current `workbench` bundle includes preview bridge and label script.
- Targeted server preview/model test -> passed.
- Windows `npm.cmd run build:desktop` with repository toolchain -> passed; `target/release/renovel-native.exe`, 21,037,568 bytes, SHA-256 `14CF993562CBABACD65943671BA3FE4973348C99D45C906165C1020D3332281C`.
- Android arm64 Rust build plus direct Gradle package -> passed; APK `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/debug/app-arm64-debug.apk`, 32,645,711 bytes, SHA-256 `7BA5611091543735C46DE892FE39E389C68389516E47846436E8436A10910FFB`.
- APK installed/launched on `emulator-5554`; no application crash was observed in the smoke log.
- Standard Tauri Android symlink step remains Windows-privilege limited; direct Gradle packaging is the validated workaround.

## Blockers / Risks
- The worktree also contains the user's/external independent-project rename and related documentation changes. Preserve them; do not restore old `fleshout` files or discard unrelated edits.
- Standard `tauri android build` reaches compilation but Windows denies its native-library symlink step; direct Gradle packaging after copying the compiled arm64 library is the validated workaround.

## Next Steps
1. Push `1d71256` and `0a843ef` only when the user explicitly confirms the remote update; do not restore `fleshout` assets.
2. Keep `模板/`, credentials, and generated artifacts ignored for future changes.

## Notes For Next Session
- Source/build commands may need `. .\\.codex\\toolchains\\env.ps1` first for Android tooling and `adb`.
- Do not commit `模板/`, `artifacts/private/`, generated Android output, or credentials.
