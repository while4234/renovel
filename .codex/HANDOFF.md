# Project Handoff

Last updated: 2026-10-14 01:02 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: committed, ready_for_review

## Current Goal
降低旧版 iframe 工作台在 23 个项目、多个并发任务和长篇小说场景中的首屏、项目打开和合并阅读器切章延迟，保持桌面端与 Android 兼容。

## Current Position
已完成目录聚合、索引工作区、单章阅读、SQLite 读连接与拆分章节索引缓存；旧接口仍保留。合并阅读器现在对正文请求做版本绑定缓存、in-flight 去重和旧响应保护。

## Recent Actions
- 新增 `/api/projects/catalog`，一次 SQL 返回章节、改写、总结/识别和运行状态计数，并支持 ETag。
- 新增 `workspace?view=index` 与 `/chapters/{chapter_id}/reader`；工作区/阅读器同步读取放到 `spawn_blocking`。
- `Storage` 增加 4 个 WAL 只读连接、批量当前改写读取、摘要可用性聚合和按 split Blob 哈希的章节索引/正文缓存。
- `apps/ui/src/workbench-bridge.ts` 使用短期缓存、请求去重、索引懒加载和旧服务器兼容回退；正文读取改走 reader 接口。
- `apps/ui/public/workbench/bridge.js` 保留上一章正文、复用 in-flight 请求并丢弃过期章节响应；`patch-legacy-progress.mjs` 追加可重复的旧版 Vue 读模型补丁。

## Changed / Relevant Files
- `apps/server/src/lib.rs`: catalog/index/reader 路由、工作区 blocking 读取和兼容投影。
- `crates/storage/src/lib.rs`, `crates/storage/src/chapter_index.rs`, `crates/storage/src/workbench.rs`: 目录聚合、只读连接、章节索引与缓存。
- `apps/ui/src/workbench-bridge.ts`, `apps/ui/src/workbench-read-cache.ts`: bridge 读缓存与延迟加载。
- `apps/ui/public/workbench/bridge.js`, `apps/ui/public/workbench/assets/Progress-DLX7DR-T.js`, `scripts/patch-legacy-progress.mjs`: 合并阅读器与可重复的旧版 bundle 补丁。

## Validation
- `cargo test -p renovel-storage -p renovel-server` -> storage 51、server 43 tests passed。
- `npm.cmd --prefix apps/ui run typecheck` -> passed。
- `npm.cmd --prefix apps/ui run test:unit` -> 121/121 passed。
- `cargo fmt --all`, `node --check ...Progress-DLX7DR-T.js`, `git diff --check` -> passed。

## Blockers / Risks
- 尚未在真实 23 项目/6 并发数据集上采集 p95 和响应字节基线；需要后续压测确认目标时延。
- 本次不要暂存既有同步任务改动及 `.codex/`、`assets/`、`novel/` 诊断/数据文件。

## Next Steps
1. 用固定 23×60 章节夹具压测 catalog、index 和 reader 的请求数、锁等待、响应大小。
2. 在桌面端与 Android WebView 进行冷启动、暖缓存、6 任务运行中验收。
3. 如需发布，构建 UI/桌面/Android 包并检查生成的旧版 bundle 补丁。

## Commit

`perf: optimize workbench read paths` (current working tree commit)

## Notes For Next Session
- 章节索引是可删除的派生缓存，source/split/rewrite 哈希仍是正文一致性的边界。
- 旧服务器没有 catalog 时 bridge 会回退到旧 `/api/projects` 路径。
