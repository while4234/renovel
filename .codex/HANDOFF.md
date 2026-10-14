# Project Handoff

Last updated: 2026-10-14 14:00 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
修复合并输出统计不一致、TXT 默认文件名为下划线、TXT/EPUB 重复导出；让项目创建和项目配置保存导出格式（默认 TXT），并完成 Windows/Android 构建、提交和推送。

## Current Position
实现已完成。合并统计改为读取实际导出预览 manifest，按 rewrite/original source 计数，并使用导出器的 originalCount/outputCount。导出请求只启用项目配置的一个格式；项目名保留中文等 Unicode 字符，文件名不再退化为下划线。创建向导和项目设置都能选择 TXT 或 EPUB，默认 TXT。

## Changed / Relevant Files
- apps/ui/src/workbench-bridge.ts: 项目导出格式持久化、单格式导出、项目名文件名、合并统计 bridge 命令。
- apps/ui/public/workbench/assets/Progress-DLX7DR-T.js: legacy 合并统计和文件名/格式读取。
- apps/ui/public/workbench/assets/Wizard-DMWAeO_F.js: 创建向导导出格式。
- apps/ui/public/workbench/assets/ProjectEditDialog-HBPVTwhR.js: 项目配置导出格式。
- scripts/patch-legacy-export.mjs: legacy bundle 可重复补丁脚本。
- crates/application/src/export.rs, crates/contracts/src/lib.rs, contracts/runtime.schema.json, packages/contracts/src/runtime.ts: mergedEpub 合同和 EPUB artifact。
- apps/server/src/lib.rs: 下载 EPUB 请求映射。

## Validation
- npm run build:ui: passed.
- npm --prefix apps/ui run test:unit: 123 passed.
- cargo test -p runtime-core export --lib: 8 passed.
- cargo fmt --all -- --check: passed.
- cargo check -p renovel-server: passed; two existing dead-code warnings.
- npm run build:desktop: passed; target/release/renovel-native.exe generated.
- Android Rust/Gradle release build: native release compilation passed. Isolated Gradle packaging succeeded and apksigner v2 verification passed; APK was copied to apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk.
- Final APK SHA-256: EC7C2569838AB21797CFDD0B30842AEE31F27F118EF8A72F0BF82A01B99C539F (31,438,427 bytes; native library 29,082,016 bytes).
- The final APK was rebuilt with the actual arm64 native library, packaged successfully in the isolated Gradle project, copied to the original output path, and verified there with apksigner v2.

## Blockers / Risks
- Existing .codex/, assets/, novel/ and other runtime/diagnostic files remain untracked and are excluded from the commit.
- The bridge file contained pre-existing worktree changes; keep the integrated file when staging this feature.

## Next Steps
1. Stage only the intentional source, generated legacy assets, patch script, handoff, and Git notes.
2. Commit fix: unify merge export format and statistics, push main to origin.
3. Keep the verified APK and desktop executable available for user acceptance.

## Commit
5ad5163701f4f1aab4b237a3a8f98e155082f380



