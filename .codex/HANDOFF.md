# Project Handoff

Last updated: 2026-10-11 12:55 +0800
Project root: `D:\workspace\reNovel`
Branch: `main`
Status: complete and pushed

## Current Goal

修复自动/半自动运行期间合并输出无法阅读、暂停/强制关闭后重启挂死、任务并发日志缺失和项目并发数不能动态生效；完成 Android 与 Windows Release 重打包、真实冒烟并推送。

## Current Position

已完成并提交 `def81c5`。合并输出在运行期间可进入，章节按完成状态显示改写正文或原文，并支持上下章。启动恢复会统一清理孤立 pipeline/summary/operation 锁并把中断中的章节恢复为 queued 检查点。总结和改写调度按项目实时读取 strategy concurrency，自动模式按项目池调度；底部任务日志合并显示总结、识别和章节级改写。

## Changed / Relevant Files

- `apps/ui/src/workbench-bridge.ts`: 合并阅读命令、自动恢复优先级、动态并发、结构化活动任务日志。
- `apps/ui/public/workbench/bridge.js`: Android/桌面合并阅读兜底、虚拟列表章节点击、上下章导航。
- `apps/ui/public/workbench/assets/Progress-DLX7DR-T.js`, `pipeline-CB9O-Iho.js`, `Progress-BU3DqSiX.css`: 生成的 legacy workbench 阅读和活动日志资源。
- `crates/storage/src/lib.rs`, `crates/application/src/lib.rs`, `crates/application/src/pipeline.rs`, `crates/application/src/summary.rs`: 启动恢复、暂停继续归一化、项目级并发。
- `scripts/patch-legacy-progress.mjs`, `scripts/patch-legacy-modes.mjs`: 可重复生成/补丁逻辑。
- `target/release/renovel-native.exe`: Windows portable Release。
- `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`: Android arm64 Release。

## Validation

- `cargo fmt --all -- --check` -> passed.
- `cargo test --workspace --no-fail-fast` -> passed.
- `npm.cmd run lint` -> passed.
- `npm.cmd --prefix apps/ui run typecheck` -> passed.
- `npm.cmd --prefix apps/ui run test:unit` -> 97/97 passed.
- `npm.cmd run build:ui` -> passed.
- `npm.cmd run build:desktop` -> passed; EXE SHA-256 `B336C0C6F73C8F790C58C3D2A764DF5A552EB26FB516EBFA00F15C1163C37372`.
- `npm.cmd run build:android:release` -> passed; APK SHA-256 `2FA58372B6F3B7A4BD7ED21344CB64C7CBBC65D0A516D9EAE13195D2684B9017`; apksigner v2 passed.
- Android emulator `emulator-5554`: automatic and semi-automatic merge reader checks passed; force-stop/relaunch changed unfinished identification from queued to processing without hang; active progress events contained chapter-level task labels.
- Windows Release CDP: automatic reader first chapter loaded and next moved `chapter-0 → chapter-1`; semi-automatic reader loaded while processing.
- Fresh Windows reader projects: automatic `3dfdf7c2-beb2-467e-bc73-bcae5bcf96f8` and semi-automatic `4f5369be-e00b-49ed-a963-c87a5d1ff2b9`; both loaded正文 from merge output before processing.

## Blockers / Risks

- Existing compiler warnings for `load_snapshot_template` and `SyncCoordinator::new` are unrelated.
- Long provider-backed full-book completion was not required for this logic smoke; real reader, stop/restart, and event paths were exercised against existing fresh acceptance projects.
- `.codex/` diagnostics, generated targets, databases, novels, credentials, and other untracked artifacts were not staged.

## Commit / Working Tree

- Implementation commit `def81c5` is pushed to `origin/main`.
- `GIT_NOTES.md` contains this validation and artifact record; this handoff file is intentionally local/ignored.
- Generated outputs remain ignored; intentional tracked product changes are committed.

## Next Steps

No required product work remains. Future sessions can install the two artifacts above and repeat the same CDP/ADB smoke if a provider-backed regression is suspected.
