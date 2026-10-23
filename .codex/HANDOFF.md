# Project Handoff

Last updated: 2026-10-23 (Asia/Shanghai)
Project root: D:/workspace/reNovel
Branch: main
Status: Android wallpaper alignment fixed and validated

## Current Goal

让安卓自定义皮肤使用用户提供的原图时，状态栏、顶部导航与正文共享一张连续且正确对齐的壁纸；重新打包、实测、提交并推送。

## Current Position

宿主页面单独绘制自定义壁纸，Workbench iframe 透明且不再读取/绘制第二份图片。移动端导航已清除旧 bundle 的双层不透明背景和大范围模糊，文字仍可辨认。用户原图已在 Android 系统选图器中保存为 renovel_glass_nav_test_20261023 并应用；实际安装的 arm64 Release APK 中，390×844 与 432×960 均未见导航分割或图像错位。项目、模型、提示词、同步、设置已逐页检查。

## Relevant Files

- packages/skin/src/runtime.ts：识别工作台 iframe 并让宿主拥有唯一壁纸。
- packages/skin/test/runtime.test.ts：回归检查 iframe 不重复读图/绘图。
- apps/ui/public/workbench/mobile.css：自定义模式的透明导航样式。
- apps/ui/public/workbench/skin-runtime.js：由共享皮肤包生成。
- apps/ui/public/workbench/index.html、apps/ui/src/workbench-entry.ts、apps/ui/test/skin.test.mjs：资源版本 20261023q。
- docs/skin-acceptance.md、GIT_NOTES.md：根因与验收记录。

## Validation

- npm ci、npm run lint、npm run typecheck、npm run test:contracts、npm run test:unit、npm run build 通过；皮肤包 25/25、UI 175/175 测试通过。
- Android arm64 Release APK 构建、v2 签名、覆盖安装及从模拟器回读哈希通过。最终 APK SHA-256：C348EE603753E26C0D42B28D21FE7DE88709730E6957588169EFAF4A508FB57B。
- Windows Release EXE/MSI/NSIS 重新构建；NSIS 安装退出码 0，新安装版项目和设置页正常。
- 安卓最终截图：.codex/renovel-single-wall-final-settings.png、.codex/renovel-single-wall-final-projects.png、.codex/renovel-single-wall-432x960.png。旧错位证据：.codex/renovel-clear-nav-double-wall.png。
- 用户原图、测试截图、APK、安装包与调试脚本保留本机，不纳入 Git。

## Risks / Next Steps

- 本轮仅连接 Android API 37 renovel-test 模拟器，没有物理 Android 手机。
- GitHub Actions 远端结果需在推送后核对；若访问受限，以本地 CI 等价检查为准并继续追踪。
- 后续更改共享 UI 逻辑时，Windows 与 Android 构建应串行，避免共同的 apps/ui/dist 被清理；安装后点击受影响流程。
