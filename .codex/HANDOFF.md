# Project Handoff

Last updated: 2026-10-13 21:40 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
复现 Android 长章节场景识别失败，确认根因并修复半自动总结/场景识别的瞬态失败恢复，重新生成 Windows 与 Android 包并完成验收、提交和推送。

## Current Position
修复已提交为 d450a9f（fix: recover long chapter scene requests）。半自动重试等待期间保持项目 running 但清空活动槽位，多个失败章节并行等待后作为一个批次重试；Provider 对超时、连接中断、限流和网关/5xx 增加一次可取消的瞬态重试。超长章节继续使用自然边界分片。

## Recent Actions
- 从用户原始 TXT 提取六个 Android 失败章节，建立桌面半自动工程，固定并发 1。
- 成功验收 6/6 总结、6/6 场景识别，共 77 个场景；最大章节 31,863 字。
- 重建 Windows desktop Release 与 Android arm64 Release；新 APK 安装到 API 37 模拟器并读取现有已完成工程，确认 1 章 summary/identification 均 succeeded、并发 1。
- 按用户要求停止重复长时间复测，未将临时复测工程作为最终验收证据。

## Changed / Relevant Files
- apps/ui/src/workbench-bridge.ts: 半自动重试等待和可重试错误识别。
- apps/ui/test/workbench-execution.test.mjs: 重试活动槽位回归测试。
- crates/providers/src/lib.rs: Provider 瞬态请求重试。
- apps/server/src/lib.rs: timeout recovery 回归契约。
- target/release/renovel-native.exe: Windows Release。
- apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk: Android arm64 Release。

## Validation
- cargo test --workspace --no-fail-fast -> passed.
- cargo fmt --all -- --check, git diff --check, npm.cmd run lint, UI typecheck -> passed.
- npm.cmd --prefix apps/ui run test:unit -> 121/121 passed.
- npm.cmd run build:desktop -> passed; SHA-256 96C06A8174F80B25F6960B1FD82AEE2921AB471E36B710B813CC1E5853838BF2.
- npm.cmd run build:android:release -> passed; APK 30,766,798 bytes, SHA-256 50340D78E93B1AAAA03A9B357F8F35784A112D5A2F1B88E9F6A4D24B577D1DD; apksigner v2 verified.
- npm.cmd run release:check -- --strict -> passed.
- Final successful semi-automatic evidence: .codex/scene-identification-long-chapters-final.json (status-only local evidence; source/model response bodies not committed).

## Blockers / Risks
none

## Next Steps
1. origin/main contains the pushed commits; install the APK only if a later device re-test is requested.

## Notes For Next Session
- .codex/ contains local diagnostics and temporary scripts; do not stage them.
- Stop the exact renovel-native.exe process before rebuilding the desktop package.

