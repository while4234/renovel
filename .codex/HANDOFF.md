# Project Handoff

Last updated: 2026-10-07 10:05 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: done

## Current Goal
让桌面端同步中心保持第二张参考图的布局：左侧工作台导航常驻，同步内容只占主内容区；移动端继续使用顶部横向导航，并重新打包 Windows 桌面程序。

## Current Position
同步中心不再渲染重复的页内横向路由栏。同步挂载节点固定到 `.main-container` 的几何区域，首次直接进入同步路由时会等待旧版工作台壳体完成渲染后再显示，避免覆盖桌面侧边栏。

## Recent Actions
- 修改 `apps/ui/public/workbench/sync-center.js`：删除重复导航，保留主内容区挂载，并用 `MutationObserver` 等待 `.main-container` 出现。
- 清理 `apps/ui/public/workbench/mobile.css` 中已废弃的页内路由栏样式；现有移动端侧边栏横向规则保留。
- 增加桌面同步布局回归断言到 `apps/ui/test/ui-baseline.test.mjs`。
- 提交本次桌面修复：`e521d23` `fix: keep desktop sync center beside sidebar`；随后用 `d77d464` 更新内嵌工作台资源版本，避免复用旧缓存。

## Changed / Relevant Files
- `apps/ui/public/workbench/sync-center.js`: 同步页挂载和路由生命周期。
- `apps/ui/public/workbench/mobile.css`: 旧版工作台的移动端导航和同步页响应式样式。
- `apps/ui/test/ui-baseline.test.mjs`: 同步导航与桌面壳体布局断言。
- `apps/ui/public/workbench/index.html`, `apps/ui/src/workbench-frontend.tsx`: 桌面工作台资源缓存版本。
- `target/release/renovel-native.exe`: 当前桌面发布产物。

## Validation
- `npm.cmd --prefix apps/ui run test:unit` -> 50 passed。
- `npm.cmd --prefix apps/ui run typecheck` -> passed。
- `node --check apps/ui/public/workbench/sync-center.js` -> passed。
- `git diff --check` -> passed。
- `npm.cmd run build:desktop` -> passed; portable executable rebuilt。
- EXE SHA-256: `EB60CD9DC1AE8227A598CDE24C426FC067BEEBD7FD8F20062E52ADFFD4AB1DDD`。

## Blockers / Risks
- none for the requested desktop package.
- Android release implementation/docs are isolated in the preceding Android commits and were intentionally excluded from `e521d23`; `.codex/` diagnostics remain untracked。

## Next Steps
1. Launch `target/release/renovel-native.exe` and open 同步 to perform a manual visual check if needed.
2. Keep Android release changes isolated in their own commit before any Android repackaging。

## Notes For Next Session
- The sync extension is a static asset under `apps/ui/public/workbench`; `npm.cmd run build:desktop` embeds it into the executable through the normal `build:ui` hook。
- If the desktop EXE is locked, close only the process whose path is `D:\workspace\reNovel\target\release\renovel-native.exe` before rebuilding。
