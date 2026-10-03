# Project Handoff

Last updated: 2026-10-03 11:35 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: complete; awaiting user acceptance

## Current Goal
修复模型列表按供应商/凭据隔离、Custom 协议显示、模板导入与软删除冲突，并重新生成 Windows 与 Android 产物。

## Current Position
提交 `df367c8` 已包含全部代码修复。未填写或新填写的 API Key 会走 preview 模型接口，不再按相同 Base URL 复用首个已保存模型；已保存模型按 provider、protocol、Base URL、模型 ID 和 credentialRef 精确匹配。Custom 标签显示为 OpenAI Compatible 或 Anthropic Compatible。模板导入会校验文件、处理软删除唯一键冲突、刷新左侧列表并正确报告 skip。

两个 `D:\workspace\reNovel\模板` JSON 已通过最终 EXE 的本机 API 导入数据库；导入结果为 4 个活动模板，两个新增模板名称因已有名称自动加后缀。每份导入文档验证到 13 个分类和非空提示词。关闭并重启最终 EXE 后，API 和提示词管理页面仍显示 4 个模板。

## Changed / Relevant Files
- `apps/ui/src/workbench-bridge.ts`: native credential hydration, exact model connection matching, preview routing, import validation and refresh.
- `apps/ui/public/workbench/assets/ModelManagement-CGJkAAxC.js`: passes protocol and opaque credentialRef through legacy model UI.
- `apps/ui/public/workbench/provider-labels.js`, `apps/ui/public/workbench/index.html`: protocol-specific labels and cache bust.
- `crates/storage/src/lib.rs`, `crates/templates/src/lib.rs`: soft-deleted template lookup and conflict-safe import; deleted rows are never restored by import, and restart durability/project persistence are covered by file-backed tests.
- `apps/native/src-tauri/src/host.rs`: single-instance lock path is retained after release to avoid an unlock/delete/recreate race that could start two desktop instances against one database.
- `apps/native/tauri-plugin-android-bridge/android/src/main/java/com/while4234/renovel/mobilebridge/RenovelMobileBridgePlugin.kt`: durable credential writes/deletes.

## Validation
- UI typecheck/build pass; UI unit tests 17/17 pass.
- `renovel-templates` 11/11, storage 32/32, server 16/16; Rust fmt check and diff check pass.
- Follow-up storage/template tests: 34 storage tests and 11 template tests pass; explicit SQLite `synchronous=FULL` is configured for restart durability.
- Native lock regression test passes: `cargo +stable test -p renovel-native instance_lock_blocks_a_second_owner_and_recovers_after_drop`.
- Windows EXE: `target/release/renovel-native.exe`, SHA-256 `2ADCE2A20667A6EBEF07B36F870041D5D0A93E6C3934DB4109E82FAA7955650A`.
- Android arm64 debug APK: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/debug/app-arm64-debug.apk`, SHA-256 `5E39F1E1DCBFC65A272F3ADA5FAA8248D2CD057AD245B61FDF5B5E7285CA5705`; built with direct Gradle after copying the rebuilt Rust arm64 library.
- The standard Tauri Android wrapper still hits the Windows symlink privilege limitation; direct Gradle packaging succeeds.

## Persistence Scope
Desktop and Android both use the stable application identifier `com.while4234.renovel` and each platform's app-data `renovel.db`; restart persistence is verified on Windows. PC and Android sandbox databases remain per-device stores unless a future sync/import feature is added.

## Next Steps
User will perform final acceptance. Do not restore old templates or models; the user chose to reconfigure them.
