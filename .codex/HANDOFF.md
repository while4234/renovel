# Project Handoff

Last updated: 2026-10-06 16:20 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: done

## Current Goal

修复 Android 端模型保存、模板导入和电脑配置迁移，并用真实 Android 操作完成模型、模板和 `gaz` 小说工程的端到端验收。

## Current Position

修复版 arm64 debug APK 已安装到 `renovel-api37`，真实 Android 验收完成。改写阶段门禁修复已提交到 `ee55525`；工作区只保留用户预先存在的未跟踪实验文件。

## Recent Actions

- Android 端通过真实表单新增 `Android手动新增测试` 模型；供应商、名称、API Key、Base URL 均可见，保存后密钥掩码保留。
- 通过 `adb reverse` 的本地 OpenAI 兼容端点实际收到 `/v1/chat/completions` 测试请求并返回成功。
- Android 端通过 DocumentsUI 导入电脑端模板 JSON；模板冲突选择自动重命名，模板总数从 3 增至 4。
- 通过加密电脑配置包导入 4 个模型和电脑端 3 个模板，随后使用 `gaz-source-original.txt` 创建 6 章项目。
- 项目角色设置核验为 LOVE-GPT `gpt-5.6-sol` 总结模型、GCLI `抗截断-gemini-3.8-flash` 改写模型；总结/场景识别 6/6，改写 3/3，合并输出完成。
- 修复 raw workspace 章节缺少 `needsRewrite` 时误判为可用的问题：从 `rewriteReason.scenes` 推导待改写状态，确保 UI 不会跳过改写阶段。

## Changed / Relevant Files

- `apps/ui/src/workbench-bridge.ts`: `chapterNeedsRewrite` / `chapterRewriteIsUsable` 改写阶段门禁。
- `apps/ui/src/native.ts`, `apps/ui/src/desktop-bundle.ts`, `apps/ui/public/workbench/bridge.js`: Android 文件选择、凭据和加密电脑配置迁移能力（已在前序提交中完成）。
- `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/debug/app-arm64-debug.apk`: 当前验收 APK，SHA-256 `AA9242A3D6A2AF7E9FCF6C4D5CE5528C25E363AD677832953215FF38EDA744C2`。

## Validation

- `npm.cmd --prefix apps/ui run typecheck` -> passed.
- `npm.cmd --prefix apps/ui run build` -> passed.
- UI unit tests previously passed 37/37; Android Tauri/Rust compilation and offline Gradle arm64 debug packaging passed.
- Android runtime loaded the patched `index-B1tPtqrT.js` asset.
- Final Android project status is `completed`, stage `0`; `/sdcard/Download/gaz.txt` is 114,994 bytes with SHA-256 `74e4c12f47bbcfce7c8d72bfd3664fede895518232663070db830701a3f93296`.
- Final Android catalog contains 5 models (including the manual model) and 4 templates (the original 3 plus the separately imported renamed copy).

## Blockers / Risks

- The standard Tauri Android CLI still cannot create the Windows JNI symlink; the tested APK was packaged by copying the freshly compiled arm64 `.so` into the generated Gradle project before `assembleArm64Debug -x rustBuildArm64Debug`.
- Provider responses were occasionally HTTP 524 or malformed scene fields during the real run; the UI retry path and prompt evidence guard recovered the run. No final stage failed.

## Next Steps

1. Review commit `ba75ac1` (`fix: keep Android rewrite stage pending until output`).
2. Keep the pre-existing untracked experiment and inspection files unstaged.
3. No further implementation is required for the requested Android acceptance.

## Notes For Next Session

- Do not record or print API keys, passphrases, cookies, private credentials, or raw novel/prompt content.
- The Android output was selected through the real save picker and verified by device-side byte length and hash.
