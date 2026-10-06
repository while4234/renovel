# Project Handoff

Last updated: 2026-10-06 13:00 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: ready_for_review

## Current goal

修复 Android 打包程序的模型保存和模板导入，并完成可复核的 arm64 APK 与安卓模拟器 smoke 验收。

## Completed

- 修复移动端模型对话框：手机宽度下供应商/名称字段改为单列、可收缩并支持滚动，名称字段不再塌缩成竖向窄条。
- 修复 legacy 模型保存：Android 插件命令使用 Tauri v2 的 `plugin:renovel-mobile-bridge|...` 命名空间；同一 provider/model_id 再次新增时解析已有记录并走 PUT 更新，避免 SQLite UNIQUE 错误。
- 修复 Android Keystore：使用 `KeyGenParameterSpec` 配置 AES-GCM，凭据保存、读取、删除已在模拟器真实通过。
- 修复插件 ACL：`permissions/default.toml` 改为真正的 `[default]` permission set，插件命令不再被 ACL 拒绝。
- 修复模板选择：Android SAF 支持 `application/json`/JSON 扩展，legacy 和模板入口都请求 `*/*` 后在应用内严格校验 UTF-8 JSON；文档回调增加异常兜底。

## Android validation

- UI typecheck、37 个 UI unit tests、`cargo fmt --all -- --check`、`cargo test -p renovel-mobile-bridge` 全部通过。
- `npx.cmd tauri android build --apk --split-per-abi --target aarch64 --ci` 完成 Rust/UI 编译；Windows 无法创建 JNI symlink，因此将同一 release `.so` 复制到生成 Android 工程后，Gradle offline debug/release 均成功。
- Debug APK 已安装到 `renovel-api37` 模拟器并启动。真实调用验证：插件 ACL 可用、Android Keystore round-trip、系统 DocumentsUI 选择 `content://` 文档、持久授权和内容读取均成功。
- 通过同一 Android 导入路径导入桌面导出的 3 个模板，模拟器本地 API 最终保留 3 条模板记录，各含 13 个分类规则。
- 通过 legacy bridge 连续保存同一 `custom/gpt-5.6-sol` 两次，记录从 revision 1 更新到 revision 2，之后清理 smoke 模型；没有 UNIQUE constraint 错误。

## Artifacts

- Debug APK: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/debug/app-arm64-debug.apk`
  - SHA-256: `b6a9fb29e097277cfb4e8b5bf143b2d0ade3f53f7e3d24d43bd9f9dd5edfb170`
  - 58,698,579 bytes; APK v2 signature verified.
- Unsigned release APK: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release-unsigned.apk`
  - SHA-256: `8511d87b1e03c0f8d7070481ac520d5e22781ae6cb6418389de7677233992ca4`
  - 27,745,380 bytes; intentionally unsigned.

## Changed files

- `apps/native/tauri-plugin-android-bridge/android/src/main/java/com/while4234/renovel/mobilebridge/RenovelMobileBridgePlugin.kt`
- `apps/native/tauri-plugin-android-bridge/permissions/default.toml`
- `apps/native/tauri-plugin-android-bridge/src/lib.rs`
- `apps/native/tauri-plugin-android-bridge/src/mobile.rs`
- `apps/ui/public/workbench/mobile.css`
- `apps/ui/src/App.tsx`
- `apps/ui/src/native.ts`
- `apps/ui/src/workbench-bridge.ts`
- `apps/ui/test/ui-baseline.test.mjs`
- `apps/ui/test/workbench.test.mjs`

## Git

- Implementation commit: `d0ee7a6` (`fix: restore Android model and template flows`).

## Risks and next step

Android app data and Android Keystore are intentionally separate from the desktop secure store; no API key or credential is copied into the APK or handoff. The existing desktop `gaz` summary/rewrite flow was previously accepted with the configured desktop models. A real Android provider run requires entering the desktop model credentials in the fixed Android dialog; transport, persistence, template import, and project bridge paths are now verified.

Pre-existing untracked user files remain unstaged: `.codex/approved-scenes-sim.json`, `.codex/gaz-ch4-plan.json`, `.codex/plan-sim.json`, `.codex/scene-candidates.json`, and `docs/rebuild-plan/rewrite-quality-prompt-experiment.md`.
