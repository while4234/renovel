# Project Handoff

Last updated: 2026-10-03 08:50 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: TXT splitter compatibility work is implemented and the working tree is clean.

## Current Goal
让 reNovel 的简易 TXT 拆分规则覆盖 D:\ainovel 中已验证的常见中文网文标题形态，同时保持原文无损重建，并保持当前 PC 端 EXE 可直接使用。

## Current Position
拆分核心位于 `crates/text/src/split.rs`，服务端预览/确认接口和桌面端都复用同一 Rust 引擎。D:\ainovel 只作为规则参考，不是运行时依赖；reNovel 的 workbench、TXT 拆分、存储和桌面宿主是独立项目。

## Recent Actions
- 支持 `第 N 章/回/话/节/幕`、紧凑阿拉伯数字、无“第”的中文数字、中文括号章节、卷前缀和卷内章节。
- 支持 `第 N 集 ... 第 N 节`、书名括号、Markdown/正文前缀、楔子/序幕/终章/尾声/番外等特殊单元。
- 支持句末同行章节标题，并保留准确 UTF-8 字节范围；每个预览都能无损重建输入。
- 将卷内预告、灵异档案、编者语和来源站重复标题识别为边界内容，保留原文供用户确认，不做破坏性清理。
- 完成独立 workbench 命名清理；旧外部界面材料和对应个人记忆已移除。

## Changed / Relevant Files
- `crates/text/src/split.rs`: 内置标题解析、边界分类、来源站重复标题保护及中性回归测试。
- `apps/server/src/lib.rs`: 继续复用共享拆分预览/确认引擎。
- `apps/ui/public/workbench`, `apps/ui/src/workbench-bridge.ts`: 当前桌面端入口和桥接。
- `target/release/renovel-native.exe`: 本次重建的 PC 端可执行文件。

## Validation
- `node scripts/run-cargo.mjs fmt --all -- --check` -> passed。
- `node scripts/run-cargo.mjs test --workspace --no-fail-fast` -> passed；文本包 25/25，其他工作区测试全部通过。
- `npm.cmd --prefix apps/ui run typecheck` -> passed。
- `npm.cmd --prefix apps/ui run test:unit` -> 12/12 passed。
- `npm.cmd --prefix apps/ui run build` -> passed。
- `npm.cmd run build:desktop` with the repository toolchain -> passed。
- Android arm64 Rust release build with the repository NDK clang toolchain -> passed。
- Direct Gradle `:app:assembleArm64Debug --rerun-tasks -x :app:rustBuildArm64Debug --no-daemon` -> passed。
- APK installed and launched on `emulator-5554`; `com.while4234.renovel` remained running。
- Android APK: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/debug/app-arm64-debug.apk`, 31,792,207 bytes, SHA-256 `FFD09A568F64FE29CBDD9C1395824201CF6072C97D789C06E8431E85F904CCBE`。
- EXE: `target/release/renovel-native.exe`, 21,047,296 bytes, SHA-256 `2879A5285F85875AC61C781EB1B3A5137F500E838F5EB32AAF9D960752B6382D`。
- `git diff --check` -> passed。

## Blockers / Risks
- 站点许可证、广告和论坛元数据不做删除式清洗，以保持 reNovel 的无损拆分契约；它们会作为边界或待确认内容保留。
- 构建需要先加载 `.codex/toolchains/env.ps1`，再执行桌面构建命令。

## Next Steps
1. 后续若继续扩展拆分规则，先在 `crates/text/src/split.rs` 增加中性无损测试，再运行工作区测试和桌面构建。
2. 不要把外部项目代码、小说原文、凭据或生成产物加入 Git。

## Notes For Next Session
- 运行入口为 `apps/ui/public/workbench` 和 `apps/ui/src/workbench-bridge.ts`。
- 当前桌面 EXE 位于 `D:\workspace\reNovel\target\release\renovel-native.exe`。
