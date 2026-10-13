# Project Handoff

Last updated: 2026-10-13 21:16 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: ready_for_review

## Current Goal

修复半自动内容总结/场景识别在失败章节重试期间错误占用并发活动槽位的问题，完成桌面与 Android 发布包，并推送修复。

## Current Position

修复已提交在 `d450a9f`（`fix: recover long chapter scene requests`），发布记录在 `a8da15a`。半自动批次完成后进入重试等待时，桥接层现在保持项目 running 以保留暂停能力，但清空活动章节/任务日志；各失败章节的等待计时并行执行，随后以一个选中章节批次重新交给服务端并发池。Provider 对网关超时、5xx、限流和连接中断增加一次取消可控的瞬态重试。

## Recent Actions

- 为半自动多章节重试增加活动槽位回归测试；UI 全套 121/121 通过。
- 更新 server timeout recovery 回归断言，覆盖 Provider 自动恢复后的同一 client 行为。
- 构建 Windows desktop Release 与 Android arm64 Release；APK v2 签名校验通过。
- 严格发布检查 `npm.cmd run release:check -- --strict` 通过，发布清单 source commit 为 `a8da15ab779a6ac543bc13464c822627960d78b7`。

## Changed / Relevant Files

- `apps/ui/src/workbench-bridge.ts`: 半自动重试等待不再发布 phantom active logs；重试 delay 并行等待；中文网关/连接错误和 HTTP 5xx 可重试。
- `apps/ui/test/workbench-execution.test.mjs`: 半自动批量重试活动槽位回归。
- `crates/providers/src/lib.rs`: Provider 瞬态错误一次自动重试。
- `apps/server/src/lib.rs`: timeout recovery 测试与 Provider 重试契约同步。
- `target/release/renovel-native.exe`: Windows desktop Release。
- `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`: Android arm64 Release。

## Validation

- `cargo test --workspace --no-fail-fast` -> 通过。
- `cargo fmt --all -- --check`, `git diff --check` -> 通过。
- `npm.cmd run lint`, `npm.cmd --prefix apps/ui run typecheck` -> 通过。
- `npm.cmd --prefix apps/ui run test:unit` -> 121/121 通过。
- `npm.cmd run build:desktop` -> 通过；SHA-256 `80053B6CBCB415189287EB80F19BC08DD164B5C45200F647C3A2D32C484B6B9F`。
- `npm.cmd run build:android:release` -> 通过；APK 30,766,798 bytes，SHA-256 `50340D78E93B1AAAA03A9B357F8F35784A112D5A2F1B88E9F6A4D24B577D1DD`；apksigner v2 verified。
- `npm.cmd run release:check -- --strict` -> 通过。

## Blockers / Risks

- none

## Next Steps

1. 推送 `main` 当前领先 `origin/main` 的三个提交。
2. 用户可安装上述 APK 复测半自动并发 3 的失败重试阶段。

## Notes For Next Session

- `.codex/` 下有大量既存本地验收诊断，不要加入功能提交。
- 重建桌面 Release 前先停止占用 `target/release/renovel-native.exe` 的精确旧进程。
