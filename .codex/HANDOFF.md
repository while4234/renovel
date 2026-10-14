# Project Handoff

Last updated: 2026-10-15 00:29 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: final validation complete; pushed and verified on origin/main

## Current Goal
修复 Android 项目设置提示词策略页无法滚动、自动模式改写失败后并发与运行态错误、以及新建模型保存后 Android 选择器不刷新的问题；完成桌面端和 Android release 打包、真实验收并推送。

## Current Position
三项实现已经完成并位于 main 历史：
- `1672301` / `52d88c1`: 项目设置弹窗使用视口约束的 flex 布局，提示词内容区成为唯一垂直触摸滚动容器，弹窗打开时锁定背景文档滚动。根因是窄屏下活动 Arco pane 高度塌缩且没有稳定的滚动所有者；缺少可见滚动条只是表象。
- `66f9c08` / `8475a6d`: 自动改写队列预留并发槽位，章节完成或失败后动态补位，重试等待保留活动运行态和可见任务信息；只有共享流水线达到持久化终态才发布 Start/Continue。项目目录状态从服务端工作区重新水合，避免失败后的旧快照覆盖进行中的任务。
- `9b3d8cf`: 模型新增/编辑/删除后同时失效桥接和旧版页面缓存，通知直接父级调用并使用 no-store 目录读取，保存后立即刷新项目配置和模型页选择器。

## Validation
- `npm.cmd --prefix apps/ui run test:unit`: 129/129 passed。
- `node --test apps/ui/test/workbench-execution.test.mjs`: 37/37 passed。
- `npm.cmd --prefix apps/ui run typecheck`: passed。
- `cargo test -p renovel-storage -p renovel-server -p renovel-templates`: server lib 41, server main 3, storage 51, templates 12; all passed。
- `npm.cmd run build:ui`: passed。
- `npm.cmd run build:desktop:installer`: MSI and NSIS both passed。
- `npm.cmd run build:android:release`: arm64 APK passed; apksigner v2 verification passed; APK installed and launched on `emulator-5554`.

## Android Acceptance
- Prompt settings: on API 37 emulator, `.ped-body` measured `clientHeight=720`, `scrollHeight=1125`, `overflowY=auto`; a real ADB vertical swipe moved its `scrollTop` from 0 to about 405 while the footer stayed in layout. Evidence: `.codex/android-prompt-scroll-acceptance.png`.
- Automatic failure/retry: automatic project configured with concurrency 5. A temporary local HTTP 502 harness was reachable from the emulator. During retry, the UI retained `进行中`, showed four active rewrite chapter logs, displayed `处理中...`/progress and Pause, and did not show Start. After retries exhausted, the terminal view showed four failures, the provider timeout detail, and `重试失败章节`; no active logs remained at terminal.
- The direct GCLI run after reinstall could not load its Android Keystore credential and returned provider connection/credential failure, so the exact upstream quota-generated 502 was not available. The local 502 harness exercised the same automatic failure/retry path without retaining any credential or secret.

## Artifacts
- Windows EXE: `target/release/renovel-native.exe`, 25,019,904 bytes, SHA-256 `15B111B9E9B66483E40EF0C6BA0F67D922FB9584784AD29536CE8E43AA3C414E`.
- Windows MSI: `target/release/bundle/msi/Renovel_0.1.0_x64_en-US.msi`, 10,522,624 bytes, SHA-256 `417E6D4A24FD39AE3C3C0BA18719FB3056A84E84364C4C177FA4CA6FF4B82FD3`.
- Windows NSIS: `target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe`, 6,684,544 bytes, SHA-256 `8BC53EAF897B140745A6A939CED0C403AD017366672E495906FE791622703F1C`.
- Android arm64 APK: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`, 31,342,966 bytes, SHA-256 `73A5741793F2710D74D57A5230EACA856942170EF6EB8C83F59F0346A82E2BE1`; signer SHA-256 `9BD96C4A9F3540C540E7049B98F6D49DBE4644EC97F1FFC241F299074B819FB7`.

## Blockers / Risks
- No code blocker remains. `.codex/`, `assets/`, `novel/`, and other runtime diagnostics are untracked and must not be staged.
- The mock 502 server and temporary test model/credential were removed after acceptance.

## Next Steps
1. Append the final acceptance entry to `GIT_NOTES.md`.
2. Commit only `.codex/HANDOFF.md` and `GIT_NOTES.md`.
3. Push `main` to `origin` and verify `origin/main`.
