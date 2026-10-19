# Project Handoff

Last updated: 2026-10-19 14:34 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
回退提示词统一 system/user 分层，只保留 `systemPromptAfter` 在 system 最后区段的行为，并重新构建 Windows 电脑端和 Android arm64 Release 包。

## Current Position
- 总结、场景识别、改写分组和改写生成已恢复原先的 prompt 拼接与 user 内容；`systemPromptAfter` 仅在三个 provider 请求阶段追加到 system 末尾。
- Windows 电脑端完整安装包构建成功，生成 Release EXE、MSI 和 NSIS 安装包。
- Android arm64 Release 构建成功，生成 APK；APK 使用本地 Android Debug 证书并通过 APK Signature Scheme v2 验证。

## Recent Actions
- 回退提交：`055f53b revert: restore prompt layout while keeping system tail`。
- 执行 `npm.cmd run build:desktop:installer`，成功生成三个 Windows 发布产物；首次尝试因旧 EXE 被残留进程占用而失败，关闭该进程后重试通过。
- 执行 `npm.cmd run build:android:release`，成功生成 arm64 APK。
- 使用 `Get-FileHash -Algorithm SHA256` 核对产物；使用 `apksigner.bat verify --verbose --print-certs` 独立验证 APK。
- 桌面 EXE SHA-256：`40079BEAFCFE7D72A1724EC2C80D7AE8F027A1FCF7370EC46A06B15240F6B109`。
- MSI SHA-256：`CD360336D05BA07EFDF9D5C6997E93B379337C7A8EAD3286293B1E1E71059407`。
- NSIS SHA-256：`9D7C327A3068454AB06BE27D9766179228B9161CFA26AC3A200C16BF2044C631`。
- Android APK SHA-256：`41E9B5C6981752303DFDD3F2E265A9B2D4082289245CC4B499EFE18CD06C0D9A`。

## Changed / Relevant Files
- `apps/server/src/lib.rs`: 恢复原有 user prompt 布局，仅保留 systemPromptAfter 追加到 system 尾部。
- `apps/ui/src/template-editor.tsx`: 保留后置提示词位于 system 尾部的编辑器说明。
- `target/release/renovel-native.exe`: Windows Release 可执行文件。
- `target/release/bundle/msi/Renovel_0.1.0_x64_en-US.msi`: Windows MSI 安装包。
- `target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe`: Windows NSIS 安装包。
- `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`: Android arm64 Release APK。
- `.codex/HANDOFF.md`、`GIT_NOTES.md`: 本次构建记录。

## Validation
- `cargo test -p renovel-server --lib` -> 46/46 passed。
- `npm.cmd --prefix apps/ui run typecheck` -> passed。
- `node --test apps/ui/test/ui-baseline.test.mjs` -> 32/32 passed。
- `cargo fmt -p renovel-server -- --check` and `git diff --check` -> passed。
- `npm.cmd run build:desktop:installer` -> passed; EXE/MSI/NSIS generated.
- `npm.cmd run build:android:release` -> passed; arm64 APK generated.
- `apksigner.bat verify --verbose --print-certs app-arm64-release.apk` -> passed; v2 signature verified, one Android Debug signer.
- `cargo test --workspace --exclude renovel-native --no-fail-fast` -> passed.
- `cargo test -p renovel-server --lib` -> 48/48 passed.
- `cargo test -p renovel-providers --lib` -> 13/13 passed.
- `cargo test -p renovel-templates --lib` -> 12/12 passed.
- `npm.cmd --prefix apps/ui run typecheck` -> passed.
- `node --test apps/ui/test/ui-baseline.test.mjs` -> 32/32 passed.
- `cargo fmt -p renovel-server -- --check` and targeted `git diff --check` -> passed.

## Blockers / Risks
- `apps/server/src/lib.rs` retains one unrelated pre-existing formatting hunk unstaged.
- Existing `.codex/` evidence and runtime artifacts remain untracked and intentionally excluded.
- Full `cargo fmt --all -- --check` still reports pre-existing `crates/storage` formatting differences outside this task.

## Next Steps
1. Install the generated Windows and Android artifacts for device-level acceptance if desired.
2. No push was performed; the branch is ahead of origin by the local implementation and documentation commits.

## Notes For Next Session
- `systemPromptAfter` is intentionally the final system section, so a template can override earlier application prompt text; existing response parsing and source-bound validation remain the enforcement boundary.
