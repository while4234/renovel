# Project Handoff

Last updated: 2026-10-03 21:17 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: fixes validated; Windows and Android artifacts rebuilt; source committed

## Current goal

修复统一工作台中的净增字数误判、保存模型不生效、保存项目配置后已完成章节丢失，并用同一套 Web/Windows/Android 前端行为完成验证。

## Current position

- 字数口径统一为 Rust/前端共享的 `GraphemeNonWhitespaceV1`：Unicode grapheme、Unicode 空白过滤、结果减原文的净增；999/1000/1001 边界已覆盖。服务端 workspace 返回同一质量评估，章节状态、右侧统计和列表使用该结果。
- 项目配置保存通过 CAS 写入 AI 模型稳定 ID、策略目标/并发和模板副本；新运行使用保存后的 effective execution snapshot，旧运行继续使用自己的不可变快照。模型切换会清除旧绑定元数据，服务端从选中模型记录冻结协议、地址和凭据引用，日志/测试不输出凭据。
- 保存配置不会删除当前 rewrite 指针或结果；存储层在重开数据库后保留已完成章节，workspace DTO 返回当前改写与质量评估。前端保存成功后重新读取 workspace，并以 snapshot.modelId 水合配置界面，避免旧项目行覆盖新模型。
- 只改代码逻辑、状态流转、持久化、模型链路和统计口径；未修改模板、原文或改写文本。

## Relevant files

- `crates/application/src/rewrite_quality.rs`: authoritative metric and quality boundary tests.
- `crates/application/src/settings.rs`: effective snapshot/model binding and saved-model regression test.
- `crates/storage/src/lib.rs`: settings invalidation and rewrite pointer persistence regression.
- `apps/server/src/lib.rs`: effective snapshot use, workspace quality projection, fake-provider model assertion.
- `packages/contracts/src/quality.ts`, `apps/ui/src/workbench-bridge.ts`: shared metric and durable workspace/model hydration.
- `apps/ui/src/workbench.tsx` and tracked `apps/ui/public/workbench/assets/*`: shared stage/stat behavior.
- `apps/ui/test/quality.test.mjs`, `apps/ui/test/workbench.test.mjs`: boundary, bundle, save/refresh, and model hydration contracts.

## Validation

- `node scripts/run-cargo.mjs fmt --all -- --check`: passed.
- `npm.cmd run test:contracts`: passed.
- `npm.cmd run test:unit`: Rust workspace passed (including server 17, storage 35, runtime-core 72 plus integration tests); UI 25/25 passed.
- `npm.cmd --prefix apps/ui run typecheck`: passed.
- `npm.cmd run build:ui`: passed.
- `git diff --check`: passed (only Git LF/CRLF warnings).
- Fake provider server test asserts the request body model ID without exposing credentials.
- Native computer use on rebuilt Windows executable: opened project `test`; first chapter showed AI 改写, 已完成, 3.5k字, and no error/暂无内容/字数不达标 label. Saved GCLI model, received 配置已保存, reopened settings showing GCLI / 抗截断-gemini-3.8-flash, returned to workspace and retained 最终合并 100% with first chapter AI 改写 and 3.5k字. No rewrite text was analyzed.
- Full Tauri Android build compiled latest UI and Rust, then hit Windows symbolic-link restriction. Equivalent copy path was used: latest `.so` from `target/aarch64-linux-android/debug` and latest `apps/ui/dist` copied into generated Android project before Gradle. Gradle arm64 debug APK succeeded; embedded Rust `.so` hash matched the source `.so`.

## Build artifacts

- PC: `D:\workspace\reNovel\target\release\renovel-native.exe`
  - SHA256: `3B5293571E78A4679CC394A1CBA19ED89252C2C7E9C6269348D9D7923BD04D3F`
- Android arm64 debug APK: `D:\workspace\reNovel\apps\native\src-tauri\gen\android\app\build\outputs\apk\arm64\debug\app-arm64-debug.apk`
  - SHA256: `3804644C4DA0D1924271F3C0C47B4ACAAEAE4FD9CAC7530864C251172BA60F5`

## Git and next step

Do not stage generated `target`, `apps/native/src-tauri/gen`, databases, novel files, credentials, or temporary build helpers. The temporary Android helper files and an out-of-scope prompt experiment were moved outside the project. The source, tests, tracked frontend bundles, handoff and Git notes are committed. Keep generated artifacts and the remaining untracked prompt experiment outside Git.


