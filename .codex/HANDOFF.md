# Project Handoff

Last updated: 2026-10-25 17:05 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: ready_for_delivery

## Current Goal
将插图预设一键生成生图提示词中的 3D 预设调整为参考图所示的中国玄幻国漫 3D 方向，并先用 GPT Image 2.5 Sunburst 做真实成图验证。风格描述保持通用，不引用具体作品名称。

## Current Position
通用风格锚点已在 RENovel 当前场景任务中使用 AI2API GPT Image 2.5 Sunburst 真实生成环境图和人物立绘；原图检查显示二者都保持参考图方向。模板实现已更新，保留 `japanese_game_cg` ID 兼容历史输入。根目录新增 `AGENTS.md`，固化串行双端构建、桌面功能冒烟、双端原生 UI 截图、Android 布局确认、分辨率矩阵及提交推送规则。

## Recent Actions
- 用竖屏 2:3 的成年幻想女性角色、成年男性人物立绘和玄幻山城环境测试同一风格锚点，验证面部体块、分束发丝、PBR 材质、轮廓光、体积雾、接触阴影、景深和三维空间层次。
- 更新 `apps/server/src/illustration_prompts.rs` 的 3D 风格指令，加入通用于人物、群像、动作、环境、建筑、道具和封面的中国玄幻国漫 3D 描述；移除具体作品名，只保留可迁移的视觉特征和反摄影/二维/塑料感约束。
- 更新 3D UI 卡片说明、生成后的公共 bundle、提示词来源文档与 Rust/UI 回归断言。
- 真实生成资产保留在当前本地运行时数据中；未写入 Git 或 handoff 的凭据、原始认证信息。
- Windows NSIS 安装包已静默安装并启动，Android arm64 APK 已覆盖安装到 API 37 `renovel-test`；两端均打开到插图工作台并查看 3D 样式卡。Android 使用原生 ADB PNG 做 UI 确认，功能验收按用户要求由用户负责。
- 本轮构建回执和截图位于 ignored `.codex/acceptance-image/20261025/3d-style-final/dual-platform-acceptance-receipt.json`。

## Changed / Relevant Files
- `apps/server/src/illustration_prompts.rs`: 3D 预设的系统风格指令及回归断言。
- `apps/ui/src/illustrations/state.ts`: 3D 卡片说明。
- `apps/ui/public/workbench/illustrations.js`: 由源码重新生成的公共 bundle。
- `apps/ui/test/illustrations.test.mjs`: 3D 卡片文案断言。
- `docs/illustration-prompt-sources.md`: 当前 v5 3D 风格规则说明。
- `AGENTS.md`: 项目级构建、桌面功能冒烟、双端 UI 截图、Android 布局确认、分辨率矩阵与交付规则。

## Validation
- `cargo fmt --all -- --check` -> passed.
- `cargo test -p renovel-server illustration_prompts` -> 14 passed, 0 failed.
- `npm.cmd --prefix apps/ui run typecheck` -> passed.
- `node --test test/illustrations.test.mjs` -> 46 passed, 0 failed.
- `npm.cmd --prefix apps/ui run test:unit` -> 373 total, 279 passed, 94 environment-skipped, 0 failed.
- `git diff --check` -> passed.
- Real Sunburst generation -> completed and visually checked against the attached reference for environment and character variants, including a final run without any work-specific reference phrase.
- `npm.cmd run build:desktop:installer` -> passed; NSIS/portable EXE generated and NSIS exit code 0 installed.
- `npm.cmd run build:android:release` -> passed; APK v2 signature verification passed and `adb install -r` succeeded on `renovel-test`.
- `npm.cmd run release:check` -> passed before the final documentation-only changes; rerun after the final commit must be clean.
- Installed Windows native screenshot and installed Android ADB screenshot reviewed for the affected illustration workbench; user confirmed final acceptance.

## Blockers / Risks
- `japanese_game_cg` remains the persisted style ID for backward compatibility; only its wording and UI description changed.
- Functional acceptance is user-owned per `AGENTS.md`; the desktop installed navigation smoke passed, and no Android functional pass is claimed.
- The real generated image is runtime test data and is intentionally not committed.

## Next Steps
Commit `AGENTS.md`, this handoff, and the delivery note; rerun `release:check` on the clean source tree and push the accepted commits to `origin/main`. Runtime-generated test assets remain outside Git.

## Notes For Next Session
The tested visual target is polished Chinese fantasy donghua 3D: stylized-realistic East Asian facial forms, modeled hair, PBR materials, soft subsurface scattering, rim light, contact shadows, cinematic depth and soft glow; avoid photo, flat 2D linework, cel shading and plastic surfaces.
