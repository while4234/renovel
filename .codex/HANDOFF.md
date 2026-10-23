# Project Handoff

Last updated: 2026-10-23 22:32 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal

修复 GitHub CI 门禁失败并重新推送，同时保持 `main` 与 `codex/image-skins` 同步。

## Current Position

截图显示 `main` 上 `9345087` 的 CI 失败。本地以 `npm run lint` 复现 Rust 格式门禁：`crates/storage/src/lib.rs` 有 6 处未格式化；已按 rustfmt 整理，未改逻辑。完整本地 CI 命令已通过。修复已推送到两个现存分支，它们继续指向同一提交。原玻璃皮肤验收见 `docs/skin-acceptance.md`。

## Recent Actions

- 修复 `crates/storage/src/lib.rs` 的 rustfmt 差异；使用 CI 固定的 Rust 1.97.1 rustfmt 对该文件单独 `--check` 通过。
- `npm ci`、`npm run lint`、`npm run typecheck`、`npm run test:unit`、`npm run build` 全部本地通过。
- 确认 `main` 与功能分支原先相差 6 次提交、54 个文件（+8,248 / -476）；截图数字为已提交的分支差异，工作区原本干净。
- 使用 `git merge --ff-only` 将功能分支合入本地 `main`，推送 `origin/main`，再同步两远端分支至相同提交。
- 检查全部未跟踪文件，确认项目本体源码无遗漏；新增精确的测试产物忽略规则，未删除本地文件。
- Android API37 `renovel-test`：通过系统选图器选择用户第 6 张照片，保存并应用为 `PortraitGlass`，重启和最终 APK 覆盖安装后仍保留。
- Android 安装版检查设置、项目、模型、提示词、同步、工作台与章节正文；截图 `.codex/glass-final-settings.png`、`glass-final-projects.png`、`glass-final-reader.png`。
- Windows NSIS 安装版打开项目、模型、提示词、同步、设置页面；原先的大块实心黑面板均可透出原有壁纸，25 个模型正常加载。
- 测试图和安装包留在本机，未提交到 Git；没有物理 Android 手机连接。

## Changed / Relevant Files

- `crates/storage/src/lib.rs`：仅格式整理，解除 CI 首个 lint 阻塞。
- `.gitignore`：忽略 `.codex` 本地产物、临时复现/实验文件、提取文件、小说素材和堆转储；已跟踪的交接文件仍可更新。
- `packages/skin/src/apply.ts`、`runtime.ts`、`legacy-theme.ts`：玻璃语义表面、壁纸层、正文底色。
- `apps/ui/public/workbench/skin-runtime.js`：共享源生成的旧 Workbench 运行时。
- `apps/ui/public/workbench/index.html`、`apps/ui/src/workbench-entry.ts`、`packages/skin/src/image-processor.ts`：资源版本。
- `packages/skin/test/runtime.test.ts`、`apps/ui/test/skin.test.mjs`：回归。
- `docs/skin-system.md`、`docs/skin-acceptance.md`、`GIT_NOTES.md`：设计与验收。

## Validation

- `npm ci`、`npm run lint`、`npm run typecheck`、`npm run test:unit`、`npm run build`：通过；本机 Node 24.15 的 engine 警告不影响结果，CI 根据 `.nvmrc` 用 24.19。
- `rustup run 1.97.1-x86_64-pc-windows-msvc rustfmt --edition 2024 --check crates/storage/src/lib.rs`：通过。
- `git diff --check db5dc82..main` 通过；`origin/main` 与 `origin/codex/image-skins` 最终提交相同，分支差异为 0。
- `git ls-files --others --exclude-standard`：0 个未跟踪文件；`git diff --check` 通过。
- skin 类型检查与 24/24 测试、UI 类型检查与 175/175 测试、UI 构建通过。
- Android arm64 Release APK 与 v2 签名验证通过；已安装 APK 回读 SHA-256 与构建产物一致：`54F96898DCC8C0CA556CDD5F760506D0F9B11A703B6AE33A1180A200E424778C`。
- Windows Release EXE、MSI、NSIS 构建通过；NSIS 安装退出码 0，原生窗口验收通过。
- `git diff --check` 通过；具体产物哈希见 `docs/skin-acceptance.md`。

## Blockers / Risks

- GitHub 仓库 Actions 页需登录，当前 `gh` 凭据失效；尚不能直接读取该失败作业日志或新作业状态，需在具备访问权限时核对远端门禁结果。
- 无物理 Android 手机连接；本轮验收为真实安装的模拟器 APK。
- 本地日志、数据库、小说及测试截图仍留在本机，现被 Git 忽略；不得批量 Git add 或清理。

## Next Steps

1. 在具备 GitHub Actions 访问权限时核对新提交的 CI 结果；若仍失败，按作业日志继续修复。
2. 用户如需实体手机验收，可安装 `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`，选择同一照片检查。
3. 后续逻辑修改仍需串行重建 Windows 与 Android、安装并点击受影响流程；两构建共用 `apps/ui/dist`。

## Notes For Next Session

- 本次依用户明确要求将全部现存分支合入 `origin/main`；后续推送仍需按项目规则或用户指示。
- Android adb：`.codex/toolchains/android-sdk/platform-tools/adb.exe`，包名 `com.while4234.renovel`。
- Windows 原生窗口用 node_repl `@oai/sky`；旧窗口关闭后必须重新选择 live 窗口。
