# Project Handoff

Last updated: 2026-10-07  Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: done

## Current Goal
让 Windows 桌面端同步中心保持第二张参考图的布局：左侧工作台导航常驻，同步内容只占主内容区；从同步页点击左侧其他模块可以正常切换，移动端继续使用顶部横向导航。

## Current Position
同步中心复用已注册的 `#/projects?view=sync` 路由，避免访问不存在的 `#/sync-center` 路由导致 Vue 壳体黑屏。旧链接会在同步脚本启动时归一化；同步挂载层监听 `pushState`、`replaceState` 以及自定义路由事件，所以离开同步页时会隐藏，返回时会重新显示。

## Recent Actions
- 修改 `apps/ui/public/workbench/bridge.js`：同步入口指向已注册的 projects 查询路由，并同步更新选中态。
- 修改 `apps/ui/public/workbench/sync-center.js`：兼容旧同步哈希、监听 history 路由变化、在旧路由被直接访问时恢复 Vue 工作台壳体。
- 修改 `apps/ui/src/sync-center.ts` 与 `apps/ui/test/ui-baseline.test.mjs`：统一路由常量并补充回归断言。
- 提交修复：`ca26c40` `fix: keep sync navigation inside legacy router`。

## Changed / Relevant Files
- `apps/ui/public/workbench/bridge.js`
- `apps/ui/public/workbench/sync-center.js`
- `apps/ui/src/sync-center.ts`
- `apps/ui/test/ui-baseline.test.mjs`
- `target/release/renovel-native.exe`

## Validation
- `npm.cmd --prefix apps/ui run test:unit` -> 50 passed。
- `npm.cmd --prefix apps/ui run typecheck` -> passed。
- `node --check apps/ui/public/workbench/sync-center.js` -> passed。
- `git diff --check` -> passed。
- `npm.cmd run build:desktop` -> passed。
- Real Windows Computer Use opened the rebuilt executable and verified: projects -> sync center -> projects -> sync center. The sync page remained beside the left sidebar and no black screen appeared.
- Current executable: `D:\workspace\reNovel\target\release\renovel-native.exe`。
- SHA-256: `88F116D02CA105CC75ABCA8B242EA309AC304BBB08A86BF6ED064544FA6E3EC2`。

## Blockers / Risks
- None for the requested desktop fix。
- Android release changes remain isolated in their preceding commits. Pre-existing `.codex/` diagnostics and screenshots remain intentionally untracked。

## Next Steps
- If the desktop shell changes again, rebuild with `npm.cmd run build:desktop` and repeat the real sync -> project -> sync navigation check。
- Keep Android release changes isolated from desktop-only fixes。

## Notes For Next Session
- The sync extension is a static asset under `apps/ui/public/workbench`; the normal desktop build embeds it through `build:ui`。
- If the EXE is locked, close only the process whose path is `D:\workspace\reNovel\target\release\renovel-native.exe` before rebuilding。
