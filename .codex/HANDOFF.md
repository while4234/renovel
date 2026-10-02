# Project Handoff

Last updated: 2026-10-03 07:39 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: ready_for_review; feature commit 0e32ba2 is local; no push.

## Current Goal
修复 Windows 桌面端非全屏窗口无法通过自定义标题栏移动的问题。

## Current Position
根因是 FleshOut 标题栏位于 iframe 内；iframe 内的 `-webkit-app-region: drag` 无法被 Tauri 外层 webview 识别。宿主 React 页面现在在桌面原生运行时覆盖一个避开右侧三个窗口按钮的拖拽条，并通过原生 `native_window_start_dragging` 命令启动窗口移动。

## Recent Actions
- 在 `RecoveredFleshOut` 宿主层加入桌面专用拖拽区域，仅覆盖标题栏左侧空白区域。
- 在 Tauri Rust 命令边界加入 `native_window_start_dragging`，Android 返回明确的不支持结果。
- 保留 iframe 内最小化、最大化、关闭按钮的点击区域；Android 不注入桌面拖拽层。
- 用项目本地 stable 工具链完成桌面与 Android 条件编译检查。
- 生成新的 Windows release EXE，输出到 `target/release/renovel-native.exe`。

## Changed / Relevant Files
- `apps/ui/src/recovered-frontend.tsx`: 宿主 iframe 和桌面拖拽事件接线。
- `apps/ui/src/styles.css`: 宿主拖拽条的定位、尺寸和层级。
- `apps/native/src-tauri/src/lib.rs`: 原生窗口拖拽命令及 invoke 注册。
- `apps/native/src-tauri/tauri.conf.json`: 无边框窗口配置，说明为何需要自定义拖拽区。

## Validation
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
- 未使用原生桌面自动化工具做鼠标拖拽实测；当前环境没有可用的 `mcp__node_repl__js`。构建产物已确认包含 `native_window_start_dragging`、`native-window-drag-region` 和 `data-tauri-drag-region`。
- 工作区原有未跟踪目录 `模板/` 未触碰、未提交。

## Next Steps
1. 在 Windows 桌面端启动最新 EXE，拖动标题栏左侧空白区域确认窗口位置改变。
2. 确认右侧三个窗口按钮仍可点击，再进行用户验收。

## Notes For Next Session
- Rust 命令和 UI 构建需要先 dot-source `.codex/toolchains/env.ps1`；仓库声明的 1.97.1 工具链在当前机器缺少可用 cargo 组件。
- 不要提交 `模板/` 或 `artifacts/private/` 等用户/运行时文件。
