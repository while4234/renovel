# Project Handoff

Last updated: 2026-10-13
Project root: D:\workspace\reNovel
Branch: main

## Current goal

修复半自动模式在总结、场景识别、改写阶段的失败恢复、阶段边界和运行态同步，保持单章修复隔离、批量重试遵循项目并发配置，并确保暂停后所有阶段都能立即进入项目设置。

## Current position

本轮实现已完成，功能提交为 `d08a2d1`，待推送。桥接层现在按阶段恢复失败章节：网络、超时和网关 HTTP 错误进入当前阶段重试，拒答、鉴权、模型不存在和结构性响应错误保持终态；多章重试通过单个选定批次交给服务端并发池，单章场景修复仍然隔离。半自动总结完成后停留在阶段 2，Continue 只进入阶段 3，识别阶段 Start 才发起识别请求。阶段完成、失败和暂停都会同步活动日志、待处理数量、Start/Pause 状态和失败统计。

暂停设置问题的根因是 legacy Progress bundle 中活动任务日志条件节点由手写普通 VNode 注入，暂停时条件节点被移除后破坏 Vue block 的动态子节点对齐，触发 `patchBlockChildren` 渲染异常，导致项目设置点击监听丢失；同时 ProjectEditDialog 会从尚未刷新的 RUNNING DTO 重新加锁。现已改为编译器风格的 block/renderList VNode，设置入口使用原生按钮，并让取消标记、运行集合和项目 DTO 同步清锁。该修复覆盖桌面和 Android 共用的 legacy bundle。

改写工作区恢复时保留已发布正文，只有 progress-only 轮询压缩正文；因此重启后改写统计和章节对比正文仍然可见。

## Relevant files

- `apps/ui/src/workbench-bridge.ts`: 阶段门控、可重试失败分类、选定章节批量重试、运行态同步和终态收敛。
- `apps/server/src/lib.rs`: workspace hydration 保留已发布 rewrite body，并覆盖 progress-only 压缩语义的回归测试。
- `scripts/patch-legacy-progress.mjs`: legacy/Android bundle 的暂停清理、阶段失败标签、活动任务日志、设置入口和 Vue block-safe 迁移补丁。
- `scripts/patch-legacy-modes.mjs`: ProjectEditDialog 的取消锁同步补丁。
- `apps/ui/public/workbench/assets/Progress-DLX7DR-T.js`, `ProjectEditDialog-HBPVTwhR.js`, `pipeline-CB9O-Iho.js`: 已生成的桌面/Android 静态 bundle。
- `apps/ui/test/workbench-execution.test.mjs`, `workbench.test.mjs`: 阶段边界、失败重试、并发批次、暂停清理、设置解锁和 block-safe 渲染回归覆盖。

## Validation

- UI full unit suite: 111/111 passed.
- UI typecheck and lint, `npm.cmd run test:contracts`, full workspace Cargo tests, and `git diff --check`: passed.
- `cargo fmt --all -- --check` still reports the pre-existing formatting-only diff in `crates/text/src/split.rs`; that file is unrelated and remains unstaged.
- Windows release build: passed. `target/release/renovel-native.exe`, SHA-256 `177CC2A3A031749E9317452C8C8D7E0C04F43A20DC6DAC2F79047B2FC60A49E0`.
- Android arm64 release build and apksigner v2 verification: passed. APK SHA-256 `93841CDD5FE5D0EA279666D2DAF1A9A68DE8C4974B9618B8C86A4D55B81910C5`. User manually accepted Android Start/Pause behavior, so Android UI was not repeated in this turn.
- Real Windows acceptance: after a stage was running, Pause changed the footer to Start and the gear opened the 项目配置 dialog immediately; no Vue renderer error remained. The user separately confirmed Android acceptance.

## Risks / next steps

- Only existing unused-function/linker warnings remain.
- Stage only the feature files, `GIT_NOTES.md`, and this handoff; leave the unrelated `crates/text/src/split.rs` change and ignored `.codex/`, `assets/`, `novel/`, and local diagnostics untouched.
- Push `d08a2d1` to `origin/main`, then record the final commit in the response.
