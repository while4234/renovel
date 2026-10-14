# Project Handoff

Last updated: 2026-10-14 08:08 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
修复自动模式并发调度优先级：空闲槽位按改写、场景识别、总结的顺序派发；完成桌面端与 Android release 打包验收并提交推送。

## Current Position
已修复自动调度器。改写待处理队列现在可占满全部空闲槽位；仅当没有待改写任务时才按场景识别再总结派发。改写批次中单章提前完成时，剩余改写 backlog 仍会阻止低优先级任务插队。

## Recent Actions
- 删除非改写槽位预留逻辑，改写 batch size 使用全部可用槽位。
- 删除非改写队列轮转游标，固定 repair/identification/summary 顺序。
- 更新 UI 调度回归断言，保留单改写任务时剩余槽位可运行低优先级任务的兼容行为。
- 完成 UI 121/121、Rust workspace、契约和格式校验。
- 完成 Windows MSI/NSIS 安装包与 Android arm64 release APK；APK v2 签名通过。
- npm run release:check -- --strict 通过。

## Changed / Relevant Files
- apps/ui/src/workbench-bridge.ts: 自动模式共享并发池与 lane priority。
- apps/ui/test/workbench.test.mjs: 调度优先级静态回归断言。
- GIT_NOTES.md: 已记录本次修复、构建验收和 commit。
- .codex/HANDOFF.md: 本交接记录。

## Validation
- npm --prefix apps/ui run typecheck -> passed.
- npm --prefix apps/ui run test:unit -> 121 passed.
- npm run lint:rust -> passed.
- node scripts/generate-contracts.mjs --check -> passed.
- node scripts/contract-test.mjs -> passed.
- node scripts/run-cargo.mjs test --workspace -> passed.
- npm run build:desktop:installer -> MSI and NSIS generated.
- npm run build:android:release -> arm64 APK generated; apksigner v2 verified.
- npm run release:check -- --strict -> passed.

## Blockers / Risks
- 构建日志保留两个已有 Rust dead-code warning；不影响构建。
- 工作区存在历史 .codex/、assets/、novel/ 等未跟踪诊断/数据文件，本次不纳入提交。

## Next Steps
1. 更新 GIT_NOTES.md 并提交两个源文件。
2. 推送 main 到 origin，确认远端 commit。
3. 向用户报告优先级修复和双端包验收结果。

## Notes For Next Session
- 非改写队列只有在本轮没有剩余 rewrite backlog 时才消费槽位，避免识别/总结插队。
- 构建产物位于 ignored target/release/bundle 与 apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release。

## Commit

9ab80c8 (fix: prioritize automatic rewrite tasks)



