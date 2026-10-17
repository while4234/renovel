# Project Handoff

Last updated: 2026-10-17 12:35 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: committed and pushed

## Current Goal
修复改写任务的实时事件、共享并发调度、失败恢复，并确保多场景章节在桌面端和 Android 的改写详情中显示全部场景标注。

## Current Position
源码已完成：改写计划、字数分配、成功场景替换和章节结果会持久化到 WebView storage。暂停后开始、页面/桥接层重载、原生重启和 `retry_failed` 会复用同一来源/配置绑定的成功结果，只继续未完成任务；只有显式章节“重新改写”清除该章节的 resume 状态。识别结果会统一规范化为包含完整 `scenes`/`markers` 的结构，兼容旧版逐条 `rewriteSuggestion.markers` 数据，避免多场景只显示一条批注。

## Changed Files
- `apps/ui/src/workbench-bridge.ts`: resume 持久化、失败章节选择、旧版多场景识别结果规范化及完整 marker 映射。
- `apps/ui/test/workbench-execution.test.mjs`: 持久化失败场景重试和多场景批注回归测试。
- `GIT_NOTES.md`: 本次验证与发布产物记录。

## Validation
- `npm --prefix apps/ui run test:unit`: 139/139 passed。
- `npm run test:contracts`: passed。
- `npm run build:ui`: passed。
- `npm run build:desktop:installer`: EXE/MSI/NSIS passed。
- `npm run build:android:release`: arm64 APK passed; apksigner v2 passed。
- Android fresh-install UI acceptance: project `f6bb3cb8-7619-4204-b142-b5c6edd52850`, AI rewrite view showed `已匹配 3/3 个场景` and 3 `.renovel-scene-annotation-item` rows without switching projects.
- Desktop rebuilt-EXE UI acceptance: project `555edeb8-115e-4e79-ba81-ed777c65446a`, AI rewrite view showed `已匹配 3/3 个场景` and 3 annotation rows.
- Screenshots: `.codex/android-multi-scene-annotations-final-apk.png`, `.codex/desktop-multi-scene-annotations-final.png`.
- Existing unrelated `cargo fmt --check` difference remains at `crates/storage/src/lib.rs:2574`; no Rust source was changed for this task.

## Release Artifacts
- Android APK: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`, SHA-256 `D38575B916727EDC5D9EB3CB6619F9C45118DB59C5476CDE22CECB824B7994AE`.
- Windows EXE: `target/release/renovel-native.exe`, SHA-256 `B3D0C39A1D299C8A5D015BD537054722D2A367309F79370EAE0350F6D784F07E`.
- Windows MSI: `target/release/bundle/msi/Renovel_0.1.0_x64_en-US.msi`, SHA-256 `A641BBFD63A2A5C8B3457A22FB462F95DEF9A39D26073B0D0C79AAAB620D84E1`.
- Windows NSIS: `target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe`, SHA-256 `DC8562E61B6919DB540C35E9F82A654DECF59D38FC406085B38F4DA7C04801F1`.

## Commit
- `1e08358` (`fix: persist rewrite resumes and show all scene annotations`) pushed to `origin/main`.
- Self-evolution finish hook completed with no new lessons to promote.

## Next Steps
- Future Android provider-backed acceptance should verify the model credential is hydrated in Keystore before starting a run.

## Risks
- Do not stage `.codex/` runtime databases, logs, screenshots, test credentials, or novel fixtures.
