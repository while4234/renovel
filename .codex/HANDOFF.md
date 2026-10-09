# Project Handoff

Last updated: 2026-10-09 12:45 +08:00
Project root: `D:\workspace\reNovel`
Branch: `main`
Status: done

## Current Goal
让模型思考深度按模型 ID 关键词自适应，并完成桌面端与 Android release 构建；根据用户要求，只对已配置的 GCLI Gemini 模型做一次真实思考深度请求。

## Current Position
已完成前缀模型 ID 解析、服务端能力目录驱动的思考选项、发布版内嵌前端修复，以及连接测试对指定 reasoning 的透传。真实调用 `抗截断-gemini-3.8-flash` 一次并传入 `medium`，GCLI 返回 `provider connection succeeded`；最终模型目录显示 `reasoningSupported: true` 和 `default/none/low/medium/high/max`。GPT/Claude 供应商未做额外请求，按既定官方能力处理。

## Recent Actions
- 桌面 release 使用 `custom-protocol`，启动后加载 `http://tauri.localhost/`，不再回退到开发服务器。
- Android release 重新构建并通过 V2 签名校验，APK 内含 `assets/index.html`、Workbench 页面和思考配置脚本。
- 桌面真实启动后仍显示 6 个项目；模型管理真实界面显示 GCLI Gemini 的思考深度下拉项。
- GCLI 测试接口新增可选 `reasoning`/`reasoningEffort`，用于真实 completion 探测指定深度。

## Changed / Relevant Files
- `apps/server/src/lib.rs`: 连接测试透传显式 reasoning，并复用统一映射。
- `apps/ui/public/workbench/reasoning-config.js`: 从已渲染的模型标签恢复完整模型 ID，尊重服务端 `reasoningSupported`。
- `apps/native/src-tauri/Cargo.toml`, `package.json`, `scripts/android-build.mjs`: 发布版启用 `custom-protocol` 并让双端构建带上该 feature。
- `apps/ui/src/model-capabilities.ts`, `crates/capabilities/src/lib.rs`: 关键词模型能力目录；GCLI Gemini 最终沿用 Gemini 思考能力。

## Validation
- `cargo test -p renovel-capabilities` -> 8 passed。
- `cargo test -p renovel-server --lib model_reasoning_uses_saved_depth_and_avoids_deepseek_sampling_conflicts` -> passed。
- `npm.cmd --prefix apps/ui run typecheck` -> passed。
- `npm.cmd --prefix apps/ui run test:unit` -> 74 passed。
- `npm.cmd run build:desktop` -> passed；SHA-256 `3C46D9C637C195D19F2898E628AA54E13860F776C8EF46A3C70EA58BBF04F55C`。
- `npm.cmd run build:android:release` -> passed；APK SHA-256 `2B763F847A5CD1661BC20F3100C054230512F6E844CE6D38D027669E5BD13675`，V2 signer verified。
- 桌面 API `/api/models` -> GCLI `reasoningSupported=true`，6 个项目。

## Blockers / Risks
- 本机 Android 模拟器因 ADB 长时间保持 `offline`，未完成安装后的 Android UI 操作；APK 构建、签名和资源检查已完成。
- 构建仍有既有 `SyncCoordinator::new` dead-code warning，不影响产物。

## Next Steps
1. 如需 Android UI 级验收，连接真实设备或修复本机 AVD 的 ADB offline 状态后安装当前 APK。
2. 后续新增供应商时沿用能力目录关键词和服务端 catalog，不要按显示名称硬编码单个网关。

## Notes For Next Session
- 当前用户数据位于本机用户数据目录，重启验证过项目与模型仍存在；不要清理运行时数据库或 `.codex` 诊断目录。
- GCLI 实测只做了唯一 Gemini 模型的一次 `medium` 请求；不要重复调用供应商造成额外消耗。
