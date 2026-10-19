# Project Handoff

Last updated: 2026-10-20 00:10 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: ready_for_review

## Current Goal
修复半自动改写在模型/模板切换后丢失已成功字数分配和场景产物的问题，并完成 Windows 与 Android 的真实项目验收、打包、提交和推送。

## Current Position
- 修复已完成：`apps/ui/src/workbench-bridge.ts` 使用稳定语义结构指纹恢复 rewrite checkpoint；对象字段顺序和场景顺序变化不会使 source-bound 产物失效。
- `retry_failed`/Start 继续复用已成功 allocation 与 scene replacement，只重新生成未完成场景；显式 `regenerate_rewrite` 仍是主动清空尝试的边界。
- Windows Release EXE、MSI、NSIS 和 Android arm64 Release APK 已构建；APK 已通过 v2 签名验证。
- 真实验收已覆盖桌面和 Android 模拟器：第一场景成功、第二场景失败，切换模型/模板后第二场景使用新模型重试，最终章节为 `current`。

## Recent Actions
- 添加稳定 JSON 序列化和 order-independent binding matcher，并在本地尝试与服务端 checkpoint 合并路径统一使用。
- 添加半自动冷 bridge/Start 回归：清空 localStorage、重排 workspace DTO 和 scenes 后 allocation 只调用一次，成功场景只生成一次。
- UI 161/161、TypeScript、Rust workspace tests、UI build 全部通过。
- 生成并核对 Windows/Android artifacts；Android API 37 模拟器安装包成功启动并通过 WebView CDP 驱动真实项目。

## Changed / Relevant Files
- `apps/ui/src/workbench-bridge.ts`: stable semantic rewrite binding and resume matching.
- `apps/ui/test/workbench-execution.test.mjs`: semi-automatic model/template switch and durable checkpoint regression.
- `GIT_NOTES.md`: validation, acceptance, and artifact record.
- `.codex/semi-resume-acceptance.json`: Windows real acceptance result.
- `.codex/semi-resume-android-acceptance.json`: Android real acceptance result.
- `.codex/desktop-semi-provider.jsonl`, `.codex/android-semi-provider.jsonl`: provider request evidence showing one allocation and failed-scene-only model-B retry.

## Validation
- `npm.cmd --prefix apps/ui run typecheck` -> passed.
- `npm.cmd --prefix apps/ui run test:unit` -> 161/161 passed.
- `cargo test --workspace --no-fail-fast` -> all workspace/unit/integration/doc tests passed.
- `npm.cmd run build:ui` -> passed.
- `npm.cmd run build:desktop:installer` -> EXE/MSI/NSIS passed.
- `npm.cmd run build:android:release` -> arm64 APK passed; APK Signature Scheme v2 verified.
- `git diff --check` -> passed.
- Real desktop health: native API `/api/health` returned `status=ok`, `host=native`, `contractVersion=runtime.v1`.
- Real Android: APK `versionName=0.1.0`, package `com.while4234.renovel`, emulator process and WebView CDP alive; final chapter `current`.
- `cargo fmt --all -- --check` -> reports pre-existing formatting differences in `crates/storage/src/lib.rs`; unrelated to this change and left untouched.

## Blockers / Risks
- Existing unrelated working-tree change remains in `apps/server/src/lib.rs` (format-only hunk); do not stage it with this fix.
- `.codex/` runtime evidence and generated build output remain local/ignored.
- Physical Android phone was unavailable; Android acceptance used a clean local API 37 emulator with the release APK.

## Next Steps
1. Stage only `apps/ui/src/workbench-bridge.ts`, `apps/ui/test/workbench-execution.test.mjs`, and the required `GIT_NOTES.md` update.
2. Commit the fix and push `main` to `origin`.
3. Confirm remote branch and final clean/known-dirty state.

## Notes For Next Session
- The final provider evidence must show: summary A, identification A, allocation A, generation A for window 1, generation A failure for window 2, then generation B only for window 2.
- Desktop artifact SHA-256: EXE `C4E0A967C08C7347E9011C1DAA0246DFC6D2F017540B7B593F9CC84A92AE57DE`; MSI `44D087098E3EC559DFF3A0F98FA9AAAEA202F9F21C43214627E8759114E23357`; NSIS `B6B422B92F822AE36F91827985D35F4A9266B0A2E9882BF14F52C6D089DA201A`.
- Android APK SHA-256: `E853433977091770E895A5585EC976B4CF72FBE1EC7213E2F8F64F8BF7D802DD`.
