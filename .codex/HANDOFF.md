# Project Handoff

Last updated: 2026-10-20 19:30 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
完成多场景改写在自动/半自动模式下的模型模板切换、Start、重试失败章节和重新改写验收；成功场景与字数分配可复用，显式重新改写从字数分配重置，并完成双端打包、提交和推送。

## Current Position
- 改写桥接已使用源绑定的 allocation/scene checkpoint；Start、retry_failed 和模型/模板切换只重试未完成场景，regenerate_rewrite 清空所选章节全部阶段。
- 自动模式调度器按场景独立计数，半自动模式冷启动和 960 章惰性规划已验证。
- 进度事件使用当前快照，长书不会累积历史运行行；同步包隔离项目外的模型/模板目录。

## Recent Actions
- 重新跑 UI、契约和 Rust 全量测试：UI 163/163、契约通过、Rust workspace 全部通过。
- 重新构建 Windows EXE/MSI/NSIS 和 Android arm64 Release APK，APK v2 签名通过。
- 桌面真实半自动项目：模型/模板切换后重试失败章节，字数分配与成功场景复用，最终 current。
- 桌面真实自动项目：首轮场景 A 失败、场景 B 成功；切换后重试失败章节复用 B，仅重做 A，最终 pending。
- Android API 37 模拟器安装最终 APK，MainActivity resumed；半自动项目创建、切换、重试和最终 current 通过。

## Changed / Relevant Files
- `apps/ui/src/workbench-bridge.ts`: source-bound rewrite resume, independent scene retry, lazy planning, progress snapshot.
- `apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js`: current-frame legacy progress rendering.
- `scripts/patch-legacy-progress.mjs`: idempotent progress patch.
- `apps/ui/test/workbench-execution.test.mjs`, `apps/ui/test/workbench.test.mjs`: retry, model/template switch, automatic/semi-automatic regressions.
- `crates/storage/src/lib.rs`, `crates/storage/src/sync_package.rs`, `crates/templates/src/lib.rs`: checkpoint and sync isolation behavior.

## Validation
- `npm.cmd --prefix apps/ui run typecheck` -> passed.
- `npm.cmd --prefix apps/ui run test:unit` -> 163/163 passed.
- `npm.cmd run test:contracts` -> passed.
- `cargo test --workspace --no-fail-fast` -> passed.
- `npm.cmd run build:desktop:installer` -> EXE/MSI/NSIS passed.
- `npm.cmd run build:android:release` -> arm64 APK and v2 signature passed.
- `git diff --check` -> passed.
- Final artifact SHA-256: EXE `9F7F7CBE303E098BE80BE8FB86DFE8402C00E99E0B7E367AF70C91E6602872BE`; MSI `025717426C5E28951346E3BDA0538547D0607001EB987E987BC16FB3950A9E85`; NSIS `AEC89C05E0DB594DF5998572C8F66B08C9BCACCF19669A00E4530391E04C30E2`; APK `3B1E338C055053AC55D1999B07C343CD07ADE5A60A7BBBA4582312EE0E922F64`.

## Blockers / Risks
- Physical Android phone was not connected; runtime check used the local `renovel-test` API 37 emulator.
- Existing unrelated Rust format differences remain outside this change; workspace tests and targeted build passed.

## Next Steps
1. Push commit `a2277ea` to `origin/main`.
2. Verify remote HEAD and clean tracked working tree.

## Notes For Next Session
- Do not stage `.codex/` runtime evidence, generated APK/installer outputs, logs, novels, or secrets.
