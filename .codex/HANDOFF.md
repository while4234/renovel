# Project Handoff

Last updated: 2026-10-13
Project root: D:\\workspace\\reNovel
Branch: main

## Current goal

修复改写章节全部显示“已匹配 0 个场景”的问题，重新打包并在真实项目的 AI 改写阶段验收后提交推送。

## Current position

已完成并准备提交。根因是改写页通过 `get_project?summaryOnly=true` 读取紧凑工作区，章节正文被省略为空；场景标记仍在，但旧批注逻辑直接在空正文中查找，所以匹配数和原文片段都变成 0/未找到。

`apps/ui/public/workbench/bridge.js` 现在在批注计算前按章节调用 `get_chapter_original_content` 加载完整原文，支持引号和 UTF-8 字节范围两种场景定位，并保留切换章节时的异步视图保护。`apps/ui/test/merge-reader.test.mjs` 增加了紧凑章节、中文/emoji、引号和字节范围的回归覆盖。

真实项目 `23dd123b-4f50-413e-b5b9-f4ac55cbd9e6` 的 AI 改写阶段已打开验收，界面显示 `已匹配 1/1 个场景` 和可见原文片段；用户已确认可以看到匹配场景。

## Validation and package

- `node --check apps/ui/public/workbench/bridge.js` 通过。
- `npm.cmd --prefix apps/ui run test:unit` 通过（113/113）；`merge-reader.test.mjs` 通过（6/6）。
- `npm.cmd --prefix apps/ui run typecheck`、`npm.cmd run test:contracts`、服务器 workspace 路由回归测试通过。
- `npm.cmd run build:ui` 和 `npm.cmd run build:desktop` 通过。Windows 制品 `target/release/renovel-native.exe` SHA-256：`DB14C7F42EDCC460CA4122B392363D4C92D82F80749038E272740BDC2021BC89`。
- `npm.cmd run build:android:release` 已尝试，但本机 Android Rust 编译在 `serde` 阶段退出 101，未将失败产物作为新包交付；既有 APK 未因本次改动被覆盖。

## Next steps

只需提交本次代码与记录并推送 `origin/main`。不要提交 `.codex` 诊断文件、临时脚本、`assets/`、`novel/` 或其他范围外工作树文件。
