# Project Handoff

Last updated: 2026-10-16 03:08 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: implementation_ready_for_commit

## Current Goal
完成自动模式改写调度、事件显示和双端打包验收后提交推送。

## Current Position
- 自动模式共享模型池现在按优先级调度：手动单章重写 6，重试章节 5，普通章节改写 4，场景识别 3，总结 2。重试等待结束后会进入普通改写队列最前方；手动单章操作仍最高。
- 章节改写只有字数分配成功后才会进入场景改写；同一章节场景可并发，普通章节按章节顺序等待前一章节场景批次全部结束。
- 事件行保留字数分配和场景改写细分状态；真正拿到模型槽位后才显示「（进行中）」；等待槽位显示「（排队中）」；场景行隐藏 window-*；排队行全局最多 3 条。章节发布完成后清除该章节事件行。
- 分配失败不再回退默认分配，因此不会在未确认预算时启动场景改写；失败章节进入带退避时间的重试队列。
- 改写成功、失败场景重试复用已成功场景；完成后不会残留整章改写事件。

## Changed / Relevant Files
- apps/ui/src/workbench-bridge.ts
- apps/ui/test/workbench-execution.test.mjs
- apps/ui/test/workbench.test.mjs
- GIT_NOTES.md
- .codex/HANDOFF.md

## Validation
- npm --prefix apps/ui run typecheck passed.
- npm --prefix apps/ui run test:unit passed: 136/136.
- Added regression coverage for running suffixes, maximum three queued rows, multi-scene parallelism, full chapter event cleanup, failed-scene reuse, and automatic chapter-order gating.
- Android Release APK rebuilt, v2 signature verified, installed on emulator emulator-5554: apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk, SHA-256 AFD47783BF7FAA539720EAA448D2DC2537277B2D07B9BD82BBDDAD3C37723B8B.
- Latest APK embedded bundle is assets/index-CJ2lxu05.js; runtime inspection confirms running/queued labels and priority-6 logic. A real automatic Android project using the latest installed APK produced visible scene rows with 「（进行中）」 and 「（排队中）」, then reached automatic pending stage 5 with zero failed chapters.
- Desktop release rebuilt and launched from the new EXE. A real automatic project with the local deterministic provider completed successfully; event frames contained visible running scene rows, queued rows, allocation success rows, and terminal pending stage 5.
- Desktop artifacts: EXE DA9BC9E6DD0DDDE6902ED68B9BBA1DAD7CAA690FF72DB9051195441B40BBDDF6; MSI 27D851ED61CBC66823A4476BE28953F96C3129D9C271296FD592B35508B4F7B8; NSIS 90269AB81C880384870D43FA0C1E2B728B7B545FE9DC7E3298A2FCDA43930A24.
- git diff --check clean apart from normal LF/CRLF warnings for handoff/docs.

## Risks / Limits
- The end-to-end runtime checks use the project's local deterministic provider harness to make every allocation and scene response reproducible. The source tests and event lifecycle are real; no claim is made about a remote provider's response quality.
- Untracked .codex diagnostics, user files, assets/, novel/, and generated investigation artifacts remain outside the intended commit.

## Next Steps
1. Stop the locally started desktop/mock processes.
2. Review staged diff.
3. Commit the five intended tracked files and push main to origin.
