# Project Handoff

Last updated: 2026-10-25 11:14 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: committed_pending_push

## Current Goal
让资产库的每张图片显示生图模型，并兼容旧资产；保留手动提示词保存、载入和删除能力。

## Current Position
实现、编译、安装和双端真实验收已完成，待提交并推送。资产模型信息优先读取资产 provenance，再从任务参数和当前模型目录补全名称；服务端会为旧资产补充已删除模型的名称与远程模型 ID，未改写历史资产记录。

## Recent Actions
- UI 资产卡片和预览弹窗显示模型名称与远程模型 ID；上传图片和未记录来源有明确回退文案。
- 服务端工作区响应按资产 provenance 查找模型记录，即使模型已软删除也补充历史名称和 capability 远程 ID。
- 增加旧资产模型展示、已删除模型补全的回归测试。
- 保留原有手动提示词保存、载入和历史删除实现（已在 `542ada7` 提交）。
- 重新构建 Windows EXE/MSI/NSIS 与 Android arm64 APK，并安装到 Windows WebView2 和 `renovel-test` 模拟器。

## Changed / Relevant Files
- `apps/ui/src/illustrations/components.tsx`: 资产模型 provenance 解析、卡片/预览展示。
- `apps/ui/src/illustrations/workspace.tsx`: 向资产库传递任务和模型目录。
- `apps/ui/src/illustrations/types.ts`: 保留任务请求参数以解析远程模型。
- `apps/ui/src/illustrations/styles.css`: 模型标签布局。
- `apps/server/src/illustrations.rs`: 旧资产模型 provenance 响应补全。
- `apps/server/src/illustration_tests.rs`: 已删除模型历史 provenance 回归测试。
- `apps/ui/test/illustrations.test.mjs`: 旧资产、当前模型和上传来源展示回归测试。
- `apps/ui/public/workbench/illustrations.js`, `illustrations.css`: 构建后的工作台资源。

## Validation
- UI typecheck、lint、`git diff --check` 通过；单元测试 373 个：279 passed、94 environment-skipped、0 failed。
- `renovel-server` targeted test `workspace_enriches_deleted_image_model_provenance` 通过；仅保留既有 Rust warning。
- Windows 构建：`target/release/renovel-native.exe`、MSI、NSIS 均成功。
- Android 构建：arm64 APK 成功，`apksigner` v2 验证通过。
- 资产库真实验收：Windows 3 张、Android 1 张旧资产均显示历史模型信息；截图在 `.codex/acceptance-image/20261025/asset-model/`。
- 手动提示词真实验收：Windows/Android 均完成输入、保存、载入、删除；截图在 `.codex/acceptance-image/20261025/manual-prompt/`。

## Release Artifacts
- Windows EXE: 30,035,456 bytes, SHA-256 `787C0B432C438A98BF3392620F4A1998FA8ADA8A9BAAEC5DDEA919B52B005344`。
- Windows MSI: 12,390,400 bytes, SHA-256 `85BAC47FEEC19AE02FED056DF588ABB2FFE22B8905A5061F0A8F6279B0132629`。
- Windows NSIS: 8,047,086 bytes, SHA-256 `F3040119AC5428409F760D0CD9DF2B359637B8DE86C7DDDA14B4FD9EC6ABEAC2`。
- Android APK: 36,954,702 bytes, SHA-256 `35B17CC919ECC56B96B13FF78743571B71A95993763312531433A083B673BF4A`。

## Blockers / Risks
None known. Runtime databases, screenshots, credentials and build outputs remain ignored; source changes do not persistently rewrite old asset rows.

## Next Steps
1. Amend the commit with the final commit reference in `GIT_NOTES.md`.
2. Push `main` to `origin` and verify the remote head.

## Notes For Next Session
Keep the asset model resolver provenance-first. When changing illustration UI or logic, rebuild both desktop and Android, install and exercise the affected native flows before delivery.
