# Project Handoff

Last updated: 2026-10-23 22:21 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal

将全部现存分支的代码合入 `main` 并推送远端，使分支差异视图归零。

## Current Position

远端仅有 `main` 与 `codex/image-skins` 两个分支。`main` 是功能分支的祖先，已从 `db5dc82` 快进至 `9345087` 并推送；此交接记录提交也同步到两个分支后，两者指向同一提交。原玻璃皮肤验收见 `docs/skin-acceptance.md`。

## Recent Actions

- 确认 `main` 与功能分支原先相差 6 次提交、54 个文件（+8,248 / -476）；截图数字为已提交的分支差异，工作区原本干净。
- 使用 `git merge --ff-only` 将功能分支合入本地 `main`，推送 `origin/main`，再同步两远端分支至相同提交。
- 检查全部未跟踪文件，确认项目本体源码无遗漏；新增精确的测试产物忽略规则，未删除本地文件。
- Android API37 `renovel-test`：通过系统选图器选择用户第 6 张照片，保存并应用为 `PortraitGlass`，重启和最终 APK 覆盖安装后仍保留。
- Android 安装版检查设置、项目、模型、提示词、同步、工作台与章节正文；截图 `.codex/glass-final-settings.png`、`glass-final-projects.png`、`glass-final-reader.png`。
- Windows NSIS 安装版打开项目、模型、提示词、同步、设置页面；原先的大块实心黑面板均可透出原有壁纸，25 个模型正常加载。
- 测试图和安装包留在本机，未提交到 Git；没有物理 Android 手机连接。

## Changed / Relevant Files

- `.gitignore`：忽略 `.codex` 本地产物、临时复现/实验文件、提取文件、小说素材和堆转储；已跟踪的交接文件仍可更新。
- `packages/skin/src/apply.ts`、`runtime.ts`、`legacy-theme.ts`：玻璃语义表面、壁纸层、正文底色。
- `apps/ui/public/workbench/skin-runtime.js`：共享源生成的旧 Workbench 运行时。
- `apps/ui/public/workbench/index.html`、`apps/ui/src/workbench-entry.ts`、`packages/skin/src/image-processor.ts`：资源版本。
- `packages/skin/test/runtime.test.ts`、`apps/ui/test/skin.test.mjs`：回归。
- `docs/skin-system.md`、`docs/skin-acceptance.md`、`GIT_NOTES.md`：设计与验收。

## Validation

- `git diff --check db5dc82..main` 通过；`origin/main` 与 `origin/codex/image-skins` 最终提交相同，分支差异为 0。
- `git ls-files --others --exclude-standard`：0 个未跟踪文件；`git diff --check` 通过。
- skin 类型检查与 24/24 测试、UI 类型检查与 175/175 测试、UI 构建通过。
- Android arm64 Release APK 与 v2 签名验证通过；已安装 APK 回读 SHA-256 与构建产物一致：`54F96898DCC8C0CA556CDD5F760506D0F9B11A703B6AE33A1180A200E424778C`。
- Windows Release EXE、MSI、NSIS 构建通过；NSIS 安装退出码 0，原生窗口验收通过。
- `git diff --check` 通过；具体产物哈希见 `docs/skin-acceptance.md`。

## Blockers / Risks

- 无物理 Android 手机连接；本轮验收为真实安装的模拟器 APK。
- 本地日志、数据库、小说及测试截图仍留在本机，现被 Git 忽略；不得批量 Git add 或清理。

## Next Steps

1. 用户如需实体手机验收，可安装 `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`，选择同一照片检查。
2. 后续逻辑修改仍需串行重建 Windows 与 Android、安装并点击受影响流程；两构建共用 `apps/ui/dist`。

## Notes For Next Session

- 本次依用户明确要求将全部现存分支合入 `origin/main`；后续推送仍需按项目规则或用户指示。
- Android adb：`.codex/toolchains/android-sdk/platform-tools/adb.exe`，包名 `com.while4234.renovel`。
- Windows 原生窗口用 node_repl `@oai/sky`；旧窗口关闭后必须重新选择 live 窗口。
