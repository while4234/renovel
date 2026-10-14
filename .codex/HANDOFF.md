# Project Handoff

Last updated: 2026-10-15 11:40 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: system prompt prefix/suffix selector implemented, packaged, and runtime-accepted

## Current Goal
让系统破甲提示词在模板管理和项目提示词策略中支持前置/后置两个位置；旧模板保持前置值，后置值为空；编辑、保存、重载和导出都保留两个字段。

## Current Position
- 模板编辑器和生成的 PromptManagement 资产使用同一个位置选择器；选择后只显示对应文本框，保存写回 `systemPrompt` 或 `systemPromptAfter`。
- 生成的项目配置对话框使用相同选择器，并将后置值写入项目自定义提示词；加载顺序保证显式空后置值不会被模板默认值覆盖。
- V1 兼容字段继续使用 `breakthroughTemplate`，后置值使用 `breakthroughTemplateAfter`；缺失字段按空字符串处理。
- 功能提交为 `6276ba0 feat: add system prompt position selectors`。

## Changed Files
- `apps/ui/src/template-editor.tsx`
- `apps/ui/test/ui-baseline.test.mjs`
- `apps/ui/public/workbench/assets/PromptManagement-D12WuRb_.js`
- `apps/ui/public/workbench/assets/ProjectEditDialog-HBPVTwhR.js`
- `apps/ui/public/workbench/assets/ProjectEditDialog-D1P7b8u7.css`
- `scripts/patch-legacy-prompts.mjs`
- `scripts/patch-legacy-modes.mjs`

## Validation
- UI typecheck passed; UI unit suite passed 133/133; UI baseline passed 30/30.
- Rust template tests passed 12/12; targeted server suffix-order test passed.
- UI build passed; Windows EXE/MSI/NSIS packaging passed.
- Android arm64 release APK built and `apksigner verify --verbose --print-certs` passed. APK SHA-256: `1B1ECD5F4AC679F2EB8C749CC4EB7FDB1A32199C68239C6142C5B79A2192683C`.
- Desktop Computer Use acceptance: selected the suffix, entered a value, saved, restarted the desktop app, and verified the suffix remained.
- Android emulator acceptance: installed the APK on `emulator-5554`, opened prompt management, selected the suffix, entered `ANDROID_SUFFIX_ACCEPTANCE`, received “保存成功”, reloaded the page, and verified the suffix through the UI bridge and exported JSON. The emulator runs headless, so Windows Computer Use could not enumerate a visible emulator window; adb screenshots/input and WebView CDP were used for the simulator UI.

## Blockers / Risks
- The Android emulator is headless and has no targetable Windows window. The app and API were reachable through the emulator WebView and the acceptance path completed.

## Next Steps
- Push `main` and verify the remote commit.
- Release artifacts are in `target/release` and `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64`.
