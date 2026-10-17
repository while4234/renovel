# Project Handoff

Last updated: 2026-10-17 14:47 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: changes validated; commit and push pending

## Current Goal
修复改写任务的实时状态、失败恢复和配置重试次数，确保章节“重试”只继续未完成场景，并在桌面端和 Android 上完成真实验收后发布。

## Current Position
已定位并修复两个相关问题：项目设置页保存的 `strategyJson.autoRetryCount` 没有覆盖过期的运行快照，导致实际执行按快照中的 0 次重试；`retry_failed` 在缺少失败章节记录时也可能退化为整项目重跑。现在自动和半自动改写都会读取当前策略重试次数，失败的 provider 调用按“初始尝试 + 配置次数”重试；章节技术重试只选择持久化失败章节，复用已成功的字数分配和场景结果，不再重复调用已完成部分。

## Changed Files
- `apps/ui/src/workbench-bridge.ts`: 读取当前项目策略重试次数；保护 `retry_failed` 的改写专用路径，避免无失败记录时隐式重跑全项目。
- `apps/ui/test/workbench-execution.test.mjs`: 覆盖过期快照/当前策略为 3 次重试，以及重载后只重试失败场景并复用分配结果。
- `GIT_NOTES.md`: 本次根因、真实验收和发布产物记录。

## Validation
- `npm --prefix apps/ui run test:unit`: 140/140 passed。
- `npm run test:contracts`: passed。
- `npm run build:ui`: passed。
- `npm run build:desktop:installer`: Windows EXE/MSI/NSIS passed。
- `npm run build:android:release`: arm64 APK passed; `apksigner verify --verbose` v2 passed。
- Android real project `bbcc51eb-76f3-4b98-9d16-7f25ea8c860e` used a fresh project, the same template/model setup, and a deterministic provider that failed the first three generation attempts. Captured evidence `.codex/android-real-retry-acceptance.json` contains allocation `（进行中）`, scene 1 `（进行中）` with scene 2 `（排队中）`, then scene 2 `（进行中）`; it also records rewrite retry attempt 1 with `maxRetries: 3` and final chapter quality `passed/current` with two scenes.
- Durable bridge regression confirms after reload and `retry_failed` the successful scene is generated once, only the failed scene is generated again, and allocation remains one call.
- Existing desktop/Android multi-scene acceptance remains green: completed chapters show all scene annotations without switching project/chapter. No Rust source was changed; the unrelated `cargo fmt --check` difference at `crates/storage/src/lib.rs:2574` remains.

## Release Artifacts
- Android APK: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`, SHA-256 `EF43F3423665F88BDDC1A71F9ADEB636631F377BB2CE67C71A563319036AA83A`.
- Windows EXE: `target/release/renovel-native.exe`, SHA-256 `25E466E29CDF25129BA98A0CC8AEF7A5A415D949619531FC9F2BC60AA71FDC41`.
- Windows MSI: `target/release/bundle/msi/Renovel_0.1.0_x64_en-US.msi`, SHA-256 `06D758AB74DB71B7C3617F1534501419FAA37316C46067CF4D5545F6EE009B4A`.
- Windows NSIS: `target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe`, SHA-256 `AECEAFAAB5A6DB48BA5F6E96945C3034A29E8BDAFD72E40DC11E51A514A55FA5`.

## Pending
- Run the self-evolution finish hook, stage only the four intended tracked files, commit, push `main`, then update this handoff with the final commit.

## Risks
- Do not stage `.codex/` runtime databases, logs, screenshots, mock providers, test credentials, or novel fixtures.
