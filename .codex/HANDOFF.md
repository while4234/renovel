# Project Handoff

Last updated: 2026-10-06 20:25 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: complete

## Current Goal

统一桌面端与 Android 端 TXT 上传、章节预览和工程创建逻辑，让用户提供的小说 TXT 在两个端都能正确识别章节并完成切分；重新生成两端包并完成真实创建工程验收。

## Current Position

实现与双端验收已完成，本次章节识别修复已提交，双端包已生成并完成真实验收。Android 向导与桌面兼容工作台现在共用服务端 Rust 拆分器和统一的文件名上传协议；Android 快速选文件造成的草稿保存竞态已修复。本轮按用户提供的每个压缩包抽取一份正文 TXT 做了覆盖审计，未发现仍然无法识别的样本。

## Changes

- `crates/text/src/split.rs`: 去除文件边界 BOM 后再规范化标题，并增加 BOM 回归测试。
- `apps/ui/src/source-upload.ts`: 用 percent-UTF8 传输 Unicode TXT 文件名。
- `apps/server/src/lib.rs`: 解码上传文件名并允许新 CORS header；添加服务端回归测试。
- `apps/ui/src/App.tsx`: 上传前先持久化草稿，避免 Android DocumentsUI 选择完成后竞态上传。
- `apps/ui/src/workbench-bridge.ts`: 扩展旧工作台本地兼容识别规则、自动拆分预览回退、统一上传 header，并修正虚拟文件路径映射。
- `apps/ui/src/wizard-split.tsx`: 自定义规则得到 0 章时回退到自动规则。
- `apps/ui/test/ui-baseline.test.mjs`: 覆盖双端 Unicode 文件名上传路径。

## Validation

- `renovel-text` library tests: 26 passed.
- UI typecheck: passed; UI unit tests: 40 passed.
- Server percent-UTF8 filename test: passed; contract tests: passed.
- 8 个用户 ZIP 解压后的 730 个 TXT 输入完成章节预览回归。
- 桌面端真实创建工程：`诡案组_001.txt` 识别 4 章并创建成功。
- Android emulator `emulator-5554` 真实创建工程：`诡案组_001.txt` 预览显示 4 章，工程创建后 workspace 返回 4 章、UTF-8、sourceRevision=2、splitRevision=1。
- 当前包的原生服务端逐个抽样验证：`我真没想当救世主啊` 10 章、`重生之小玩家` 12 章、`诡案组` 5 章、`女主从书里跑出来` 11 章、`上城之下` 13 章、`我的超能力每周更新` 14 章、`我无限回档，洞悉所有底牌` 12 章、`我无限回档` 10 章、整本 `复活帝国` 689 章；9/9 均通过。
- Android emulator 真实向导复测：中文文件名 `诡案组_001.txt` 显示 4 章；用户此前失败的 `我无限回档` 内容抽样以 `wuxian.txt` 导入，预览显示 10 章（第482章至第491章）。
- Desktop release 真实向导复测：中文文件名 `诡案组_001.txt` 预览显示 4 章，标题包含卷、引子和第1–3章。
- Desktop executable: `target/release/renovel-native.exe`, SHA-256 `84634FB380ED0ADB137BB3458AFE2BE9F240936274955DFDDB39A9F2A72541E2`.
- Android arm64 debug APK: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/debug/app-arm64-debug.apk`, SHA-256 `B7165D2ACAC4EA7635D16CA8F8BDAFDBA44EDF32E84C7121165ECE1B64F32010`.

## Blockers / Risks

- The normal Tauri Android CLI reaches Rust/UI compilation but cannot create the generated JNI symlink under current Windows privileges. The final APK was assembled by copying the compiled `librenovel_native.so` into `jniLibs` and running Gradle; the APK was installed and tested on the emulator.
- Full workspace lint/format checks currently see unrelated pre-existing sync feature edits (`apps/server/src/sync.rs`, `crates/sync/`, and related files); targeted chapter/upload checks and both package builds pass. Those unrelated files remain outside this commit.

## Next Steps

1. Deliver the two package paths and validation results.
2. Keep unrelated sync/experiment files outside future commits unless explicitly requested.

## Notes For Next Session

- Preserve untracked runtime screenshots/JSON and unrelated sync work.
- Do not record API keys, cookies, credentials, or raw prompt/novel text.
