# Project Handoff

Last updated: 2026-10-14 07:04 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
降低旧版 iframe 工作台在 23 个项目、多个并发任务和长篇小说场景中的首屏、项目打开和合并阅读器切章延迟，保持桌面端与 Android 兼容。

## Current Position
优化代码已基于提交 `94d9c90` 完成桌面端和 Android arm64 release 打包；旧接口仍保留，合并阅读器继续使用版本绑定缓存、in-flight 去重和旧响应保护。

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
- `npm.cmd run build:desktop:installer` -> Windows EXE、MSI、NSIS 安装包生成成功。
- `npm.cmd run build:android:release` -> arm64 APK 生成成功，`apksigner` v2 验证通过，固定签名和 release Manifest 网络策略通过。
- `npm.cmd run release:check -- --strict` -> 通过，源码提交 `94d9c90c6fcbb12f566251290565eb680a9833e4`。
- Desktop EXE SHA-256: `E761ACCC06B5D7D7FEB5BF4500D2B43C1DEBAABADBACF72644952CA20AC5F157`。
- Android APK SHA-256: `E4E536A17ABDA1619DEB4D241415C8981BE6BF6B680D2608F39DD5B58CC1BC91`。

## Blockers / Risks
- 尚未在真实 23 项目/6 并发数据集上采集 p95 和响应字节基线；需要后续压测确认目标时延。
- 当前工作区仍有历史 `.codex/`、`assets/`、`novel/` 诊断/数据文件未跟踪，本次未纳入提交。

## Next Steps
1. 用固定 23×60 章节夹具压测 catalog、index 和 reader 的请求数、锁等待、响应大小。
2. 在桌面端与 Android WebView 进行冷启动、暖缓存、6 任务运行中验收。

## Commit

`perf: optimize workbench read paths` (current working tree commit)

## Notes For Next Session
- 章节索引是可删除的派生缓存，source/split/rewrite 哈希仍是正文一致性的边界。
- 旧服务器没有 catalog 时 bridge 会回退到旧 `/api/projects` 路径。
