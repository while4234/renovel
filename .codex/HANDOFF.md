# Project Handoff

Last updated: 2026-10-18
Project root: D:/workspace/reNovel
Branch: main
Status: sync implementation and emulator acceptance complete

## Current Goal
稳定 RENovel 局域网 sync.v2 的授权、预览、项目导入和可观测进度，并确保 Android 冷启动后能进入项目工作台查看正文、总结、场景识别和改写结果。

## Current Position
- Trusted grant 优先于旧配对表单地址/端口；预览和执行返回结构化传输错误。
- 同步执行使用持久 transfer、事件序号、项目/章节/数据类型进度、失败摘要和取消接口。
- 项目包导入校验 source/split/snapshot/template revision；失败回滚并报告明确错误。
- 项目导入后会刷新项目目录缓存。Android native_api_base 有超时与重试，避免首次 WebView 调用挂起导致项目列表永久 loading。
- 工作台阶段计数按完整章节集合聚合，书籍拆分完成显示 176/176，不再只显示当前分页的 10 章。

## Recent Actions
- Commit 1c5ca1c: fix: stabilize LAN sync and imported workspaces.
- Rebuilt Android arm64 APK and desktop acceptance EXE.
- Restored the original desktop data directory after acceptance; isolated acceptance data is preserved at .codex/acceptance-isolated-live-final.
- Another window's navigation/rewrite changes remain unstaged and were not reverted or included in the sync commit.

## Validation
- cargo test -p renovel-storage --lib --offline: 57/57.
- cargo test -p renovel-server sync::tests:: --offline: 9/9.
- cargo test -p renovel-sync --offline: 6/6.
- node --test apps/ui/test/ui-baseline.test.mjs: 32/32.
- UI typecheck and npm run test:contracts: passed.
- Android APK build and APK v2 signature verification: passed. APK SHA-256: 1F81B4E83B778CC9F166616B5C42AF8B19F56A69E22C66349BA49AB1986DF90E.
- Desktop acceptance EXE SHA-256: 2EBB033D7466E52DE0C5AEB8441536B75B45B6B6F084FE9FAE8284D001442406.
- Emulator acceptance: clean pairing, preview twice, first processed project and second unsynced project transfer; reconnect after app restart without re-pairing; Android catalog contains two 176-chapter projects; workspace/readers return 200; processed project exposes summary, scenes, rewrite, and original text; second project exposes original text.
- Final Android cold start screenshot: .codex/final-apk-screen.png; workbench detail screenshot: .codex/final-apk-real-workbench-detail.png.

## Blockers / Risks
- None for the sync scope. The working tree still contains unrelated navigation/rewrite changes from another window; do not reset or stage those files.

## Next Steps
- If continuing sync work, use commit 1c5ca1c as the baseline and keep the other window's unstaged files isolated.
