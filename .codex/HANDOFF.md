# Project Handoff

Last updated: 2026-10-06 10:20 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: Android manual model/template acceptance passed; desktop bundle transfer remains available for follow-up.

## Current goal

修复 Android 端模型保存、模板导入和电脑配置迁移能力，并用真实安卓操作验证手动新增模型、模板导入及连接测试。

## Current implementation

- `apps/ui/src/native.ts`：Android 文档读取优先使用 WebView 原生 `<input type=file>`，绕开当前 Tauri Android `ActivityCallback` 返回后偶发 IPC 挂起；native SAF 读写命令仍保留用于底层能力和导出。
- `apps/ui/src/workbench-bridge.ts`：Android legacy `openFile` 同样使用 WebView 文件选择器；模型 API 地址初始化失败会清空缓存并允许重试；成功命令清理旧错误状态；新增加密桌面配置包导入/导出命令。
- `apps/ui/src/desktop-bundle.ts`：PBKDF2-SHA-256 + AES-256-GCM 配置包格式，包内不保存桌面 credential reference。
- `apps/ui/public/workbench/bridge.js`：native 工作台显示“电脑配置迁移”面板。
- `apps/ui/test/workbench.test.mjs`：覆盖 Android 文件选择器和 API 地址重试行为。

## Real Android validation

- Final current-source arm64 debug APK installed on `renovel-api37`: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/debug/app-arm64-debug.apk`.
- APK SHA-256: `F4A2A7FADAE980D48A9DC2AC9F769DE6B1F29E9C3F66812C64B055E9B4D9E428`.
- Fresh Android data: opened model management, confirmed supplier/name/API key/Base URL fields are visible, manually added a Custom OpenAI-compatible model, saved it, and verified the list returned one row with masked key and revision data.
- Fresh Android data: opened the real “导入模板” button, selected a JSON through Android DocumentsUI, clicked “确定导入”, and verified the page changed to one template named `通用GPT` with 13 rules.
- Real connection path: a temporary OpenAI-compatible HTTP endpoint received the Android test request at `/v1/chat/completions` through `adb reverse`; the UI command history recorded `test_ai_connection` and the endpoint returned a valid chat-completion payload.
- Final APK reinstall smoke retained the saved model and template; bridge list calls returned one model and one template.

## Validation

- `npm.cmd --prefix apps/ui run typecheck` passed.
- `npm.cmd --prefix apps/ui run test:unit` passed: 37/37.
- `npm.cmd --prefix apps/ui run build` passed.
- Tauri Android Rust/UI compilation passed; the CLI still cannot create the Windows JNI symlink, so the release `.so` is copied into the generated Android project and Gradle offline `assembleArm64Debug -x rustBuildArm64Debug` passed.
- Do not report the full Android `gaz` summary/rewrite novel flow as completed: the current session verified manual model persistence, template import, and a real connection request; imported desktop credentials and the full Android project pipeline still need a separate provider-backed run.

## Git hygiene

- Intentional pending changes: `apps/ui/public/workbench/bridge.js`, `apps/ui/src/native.ts`, `apps/ui/src/workbench-bridge.ts`, `apps/ui/src/desktop-bundle.ts`, `apps/ui/test/workbench.test.mjs`, this handoff, and `GIT_NOTES.md`.
- Pre-existing user files remain unstaged: `.codex/approved-scenes-sim.json`, `.codex/gaz-ch4-plan.json`, `.codex/plan-sim.json`, `.codex/scene-candidates.json`, and `docs/rebuild-plan/rewrite-quality-prompt-experiment.md`.
- No API keys, passphrases, cookies, or raw credentials are recorded here.
