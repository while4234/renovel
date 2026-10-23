# Project Handoff

Last updated: 2026-10-23 22:12 +08:00
Project root: D:/workspace/reNovel
Branch: codex/image-skins
Status: done

## Current Goal

自定义图片皮肤的所有主要界面表面改为可透出壁纸的玻璃质感，并用用户第 6 张照片验收安卓安装版。

## Current Position

实现提交 `6e18fd2`。共享 token 在 custom 模式提供半透明表面和输入框，运行时提供 5px 背景模糊与边缘高光；正文和对比阅读为单层 62% 底色。资源版本 `20261023l`。Windows NSIS 和 Android arm64 Release 均重建、覆盖安装并实际检查；验收记录见 `docs/skin-acceptance.md` 末节。

## Recent Actions

- 用户要求推送代码；`0317486` 及此前玻璃皮肤实现已推送到新建的 `origin/codex/image-skins`，并设置为当前分支上游。
- Android API37 `renovel-test`：通过系统选图器选择用户第 6 张照片，保存并应用为 `PortraitGlass`，重启和最终 APK 覆盖安装后仍保留。
- Android 安装版检查设置、项目、模型、提示词、同步、工作台与章节正文；截图 `.codex/glass-final-settings.png`、`glass-final-projects.png`、`glass-final-reader.png`。
- Windows NSIS 安装版打开项目、模型、提示词、同步、设置页面；原先的大块实心黑面板均可透出原有壁纸，25 个模型正常加载。
- 测试图和安装包留在本机，未提交到 Git；没有物理 Android 手机连接。

## Changed / Relevant Files

- `packages/skin/src/apply.ts`、`runtime.ts`、`legacy-theme.ts`：玻璃语义表面、壁纸层、正文底色。
- `apps/ui/public/workbench/skin-runtime.js`：共享源生成的旧 Workbench 运行时。
- `apps/ui/public/workbench/index.html`、`apps/ui/src/workbench-entry.ts`、`packages/skin/src/image-processor.ts`：资源版本。
- `packages/skin/test/runtime.test.ts`、`apps/ui/test/skin.test.mjs`：回归。
- `docs/skin-system.md`、`docs/skin-acceptance.md`、`GIT_NOTES.md`：设计与验收。

## Validation

- skin 类型检查与 24/24 测试、UI 类型检查与 175/175 测试、UI 构建通过。
- Android arm64 Release APK 与 v2 签名验证通过；已安装 APK 回读 SHA-256 与构建产物一致：`54F96898DCC8C0CA556CDD5F760506D0F9B11A703B6AE33A1180A200E424778C`。
- Windows Release EXE、MSI、NSIS 构建通过；NSIS 安装退出码 0，原生窗口验收通过。
- `git diff --check` 通过；具体产物哈希见 `docs/skin-acceptance.md`。

## Blockers / Risks

- 无物理 Android 手机连接；本轮验收为真实安装的模拟器 APK。
- 大量既有未跟踪日志、数据库、小说及测试截图留在本机，不得批量 Git add 或清理。

## Next Steps

1. 用户如需实体手机验收，可安装 `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`，选择同一照片检查。
2. 后续逻辑修改仍需串行重建 Windows 与 Android、安装并点击受影响流程；两构建共用 `apps/ui/dist`。

## Notes For Next Session

- 本次依用户明确要求推送到 `origin/codex/image-skins`；后续推送仍需按项目规则或用户指示。
- Android adb：`.codex/toolchains/android-sdk/platform-tools/adb.exe`，包名 `com.while4234.renovel`。
- Windows 原生窗口用 node_repl `@oai/sky`；旧窗口关闭后必须重新选择 live 窗口。
