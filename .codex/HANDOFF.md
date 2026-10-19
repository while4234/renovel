# Project Handoff

Last updated: 2026-10-19 13:47 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
重新构建 Windows 电脑端和 Android arm64 Release 包，并核对发布产物、哈希和 APK 签名。

## Current Position
- Windows 电脑端完整安装包构建成功，生成 Release EXE、MSI 和 NSIS 安装包。
- Android arm64 Release 构建成功，生成 APK；APK 使用本地 Android Debug 证书并通过 APK Signature Scheme v2 验证。
- 本次构建包含前一阶段的提示词层级实现；未修改运行时代码。

## Recent Actions
- 执行 `npm.cmd run build:desktop:installer`，成功生成三个 Windows 发布产物。
- 执行 `npm.cmd run build:android:release`，成功生成 arm64 APK。
- 使用 `Get-FileHash -Algorithm SHA256` 核对产物；使用 `apksigner.bat verify --verbose --print-certs` 验证 APK。
- 桌面 EXE SHA-256：`559C7087106A47C5CC372151491492280100F2ED97E42B9DC030941E3B6D392A`。
- MSI SHA-256：`43EBF72EB8491283193B68C1DE428DD80D33678E50A19EB27BF074A7A1D9432F`。
- NSIS SHA-256：`5D8996E62FF6ED6A8BEC5C1CD888B3B7706299A9E1A74EFC0ECBC1774ABFF29E`。
- Android APK SHA-256：`208836CACFE3B01F7A2CD438759A243505AEB44107F929AFF4F056CBBE793133`。

## Changed / Relevant Files
- `target/release/renovel-native.exe`: Windows Release 可执行文件。
- `target/release/bundle/msi/Renovel_0.1.0_x64_en-US.msi`: Windows MSI 安装包。
- `target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe`: Windows NSIS 安装包。
- `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`: Android arm64 Release APK。
- `.codex/HANDOFF.md`、`GIT_NOTES.md`: 本次构建记录。

## Validation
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
2. No push was performed.

## Notes For Next Session
- `systemPromptAfter` is intentionally the final system section, so a template can override earlier application prompt text; existing response parsing and source-bound validation remain the enforcement boundary.
