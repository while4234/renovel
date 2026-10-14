# Project Handoff

Last updated: 2026-10-15 00:20 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: ready to push

## Current Goal
将系统破甲提示词拆分为前置提示词和后置提示词：前置放在所有上下文开头，后置放在所有上下文尾部；旧模板兼容为空后置，并支持电脑端与 Android 端编辑、保存、重新打开、导出和导入。

## Current Position
实现已完成并提交在 `69edddc` (`feat: split system prompts into prefix and suffix`)。数据层新增 `systemPromptAfter`，旧 V1 模板兼容 `breakthroughTemplateAfter`，缺失时默认为空；V1 导出会携带后置字段。服务端在改写与总结上下文拼接后置提示词，前置提示词继续位于 provider system 字段。现代编辑器和兼容旧版 PromptManagement 资源均显示两个编辑框，并支持保存、重开和导出。

## Changed / Relevant Files
- `crates/templates/src/lib.rs`: 模板模型、兼容迁移、导出和回归测试。
- `apps/server/src/lib.rs`: 上下文尾部拼接及服务端回归测试。
- `apps/ui/src/template-editor.tsx`, `apps/ui/src/App.tsx`, `apps/ui/src/workbench-bridge.ts`: 电脑端状态、编辑、持久化与兼容读取。
- `apps/ui/public/workbench/assets/PromptManagement-D12WuRb_.js`: 兼容旧版界面支持前置/后置编辑。
- `scripts/patch-legacy-prompts.mjs`: 构建时幂等修补旧版资源。

## Validation
- UI typecheck passed。
- UI unit suite: 129/129 passed。
- `renovel-templates` tests: 12 passed。
- 服务端 `prompt_tail_is_appended_after_all_user_context`: passed。
- UI production build passed。
- Windows desktop installer build passed，产出 EXE、MSI、NSIS。
- Android arm64 release build passed，APK v2 signature verification passed；APK SHA-256: `73A5741793F2710D74D57A5230EACA856942170EF6EB8C83F59F0346A82E2BE1`。

## Artifacts
- `target/release/renovel-native.exe`
- `target/release/bundle/msi/Renovel_0.1.0_x64_en-US.msi`
- `target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe`
- `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`

## Blockers / Risks
- 未连接 Android 实体设备，因此本轮完成了构建、签名和包级验收，没有执行实体机安装操作。
- `.codex/`、`assets/`、`novel/` 等运行时/诊断文件保持未跟踪，不应提交。

## Next Steps
1. 提交本交接记录和 Git 发布记录。
2. 推送 `main` 到 `origin` 并核对远端提交。

## Notes For Next Session
模板字段名称：现代 JSON 为 `systemPromptAfter`；V1 兼容导出为 `breakthroughTemplateAfter`。旧模板缺失后置字段时必须保持空字符串。

