# Project Handoff

Last updated: 2026-10-03 07:45 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: done; source baseline d6ef89e is pushed to origin/main.

## Current Goal
将当前项目的应提交代码推送到配置的远端；按用户明确要求，将根目录 `模板/` 排除并记录到 `.gitignore`。

## Current Position
应用源码及忽略规则已提交并推送到 `origin/main`，推送前远端从 `8ac4cc4` 更新到 `d6ef89e`。窗口拖拽修复提交为 `0e32ba2`；根目录 `/模板/` 已写入 `.gitignore`，本机模板文件保留且未提交。截图中九千多行是分支累计差异，并非未提交代码。

## Recent Actions
- 确认应提交源码均已提交，唯一原有未跟踪文件位于 `模板/`。
- 将根目录 `/模板/` 加入 `.gitignore`，`git check-ignore -v` 已确认规则生效。
- `git push origin main` -> pushed `main` from `8ac4cc4` to `d6ef89e`.
- 在 `RecoveredFleshOut` 宿主层加入桌面专用拖拽区域，仅覆盖标题栏左侧空白区域。
- 在 Tauri Rust 命令边界加入 `native_window_start_dragging`，Android 返回明确的不支持结果。
- 保留 iframe 内最小化、最大化、关闭按钮的点击区域；Android 不注入桌面拖拽层。
- 用项目本地 stable 工具链完成桌面与 Android 条件编译检查。
- 生成新的 Windows release EXE，输出到 `target/release/renovel-native.exe`。

## Changed / Relevant Files
- `.gitignore`: 按用户要求排除根目录 `模板/`。
- `GIT_NOTES.md`: 记录本地模板排除政策和本地提交状态。
- `apps/ui/src/recovered-frontend.tsx`: 宿主 iframe 和桌面拖拽事件接线。
- `apps/ui/src/styles.css`: 宿主拖拽条的定位、尺寸和层级。
- `apps/native/src-tauri/src/lib.rs`: 原生窗口拖拽命令及 invoke 注册。
- `apps/native/src-tauri/tauri.conf.json`: 无边框窗口配置，说明为何需要自定义拖拽区。

## Validation
- `git check-ignore -v -- 模板/<local-template>.json` -> matched `.gitignore` rule `/模板/`.
- 以下 UI/Rust/build 检查来自此前窗口拖拽修复；此次只变更忽略规则和文档。
- `npm.cmd --prefix apps/ui run typecheck` -> passed.
- `npm.cmd --prefix apps/ui run build` -> passed.
- `npm.cmd --prefix apps/ui run test:unit` -> 10/10 passed.
- `npm.cmd run test:contracts` -> passed.
- `. .\\.codex\\toolchains\\env.ps1; cargo fmt --all -- --check` -> passed.
- `. .\\.codex\\toolchains\\env.ps1; cargo check -p renovel-native` -> passed.
- `. .\\.codex\\toolchains\\env.ps1; cargo check -p renovel-native --target aarch64-linux-android` with the resolved local NDK clang -> passed.
- `. .\\.codex\\toolchains\\env.ps1; npm.cmd run build:desktop` -> passed; EXE rebuilt at `target/release/renovel-native.exe`.
- `git diff --check` -> passed.

## Blockers / Risks
- 本次本地提交收口无阻塞；`模板/` 文件保留在本机，未提交。
- 此前窗口拖拽修复已构建通过，真实鼠标拖拽验收仍未执行。

## Next Steps
1. 无剩余源码提交或推送工作。
2. 后续 Windows 验收可启动最新 EXE，确认标题栏拖拽和三个窗口按钮。

## Notes For Next Session
- Rust 命令和 UI 构建需要先 dot-source `.codex/toolchains/env.ps1`；仓库声明的 1.97.1 工具链在当前机器缺少可用 cargo 组件。
- 不要提交 `模板/` 或 `artifacts/private/` 等用户/运行时文件。
