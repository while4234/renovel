# Project Handoff

Last updated: 2026-10-18 23:20 +0800
Project root: D:/workspace/reNovel
Branch: main
Status: ready_for_review

## Current Goal
修复 Android 项目配置中“场景识别”和“改写规则”显示为空的问题，并重新打包、安装到模拟器验证后推送。

## Current Position
- 项目目录归一化时读取项目设置，把 immutable strategy 文档转换为 legacy dialog 所需的 customPrompts；没有设置时保留 customPromptsId 回查标记。
- Android 项目配置弹窗的 Arco Tabs 在移动布局隐藏非活动面板后仍保留 margin-left: -100%，导致场景/改写面板移到屏幕左侧。移动 CSS 已重置为 margin-left: 0。
- 未修改另一个窗口的章节导航或工作台导航逻辑。

## Recent Actions
- 最新 APK 已构建、安装到 emulator-5554 并冷启动。
- 使用真实项目“猎魔人小姐，我真不是血族 - 爱收集邮票的飞鸟”打开项目配置：
  - 场景识别显示 21 条规则；
  - 改写规则显示通用指导及 21 个场景规则。
- 验收截图：.codex/prompt-fix3-eaf-scene.png、.codex/prompt-fix3-eaf-rewrite.png。
- APK：apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk
- APK SHA-256：42AFC57108EB83FBC7FD032BEAB53702F0C0AB1F65326AD27B2E42FEF114FBB2
- APK v2 签名校验通过。

## Changed / Relevant Files
- apps/ui/src/workbench-bridge.ts：项目目录读取设置并 hydration customPrompts。
- apps/ui/public/workbench/mobile.css：移动端项目提示词 tabs 内容列表位置修复。
- apps/ui/test/ui-baseline.test.mjs：项目设置 hydration 和 tab 位移回归断言。

## Validation
- npm.cmd --prefix apps/ui run typecheck：passed.
- node --test apps/ui/test/ui-baseline.test.mjs：32/32 passed.
- git diff --check：passed for intended changes.
- npm.cmd run build:android:release：passed.
- APK v2 verification：passed.
- Emulator acceptance：scene rules 21 visible; rewrite common and 21 scenario rules visible.
- No real Android phone was connected to ADB；physical-device installation remains a separate user test.

## Blockers / Risks
- apps/server/src/lib.rs has an unrelated formatting-only unstaged change from the other window; do not stage or reset it.
- .codex/ evidence and other untracked artifacts remain intentionally excluded.

## Next Steps
1. Commit the three UI files plus this handoff and GIT_NOTES.md.
2. Push to origin/main.
3. Install the APK on a physical phone if final device acceptance is required.
