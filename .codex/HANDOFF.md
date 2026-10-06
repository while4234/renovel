# Project Handoff

Last updated: 2026-10-07
Project root: D:\workspace\reNovel
Branch: main
Status: complete

## Current Goal

完成 RENovel 桌面端与 Android 端同步中心的跨设备入口和手机竖屏自适应，并用真实桌面包、Android APK 和双端同步模拟完成验收。

## Current Position

同步中心的既有 Rust/协议实现保持不变；本轮修复工作台导航、同步页路由切换、深色视觉一致性和窄屏布局。同步页现在自带四项工作台导航，离开同步页后 legacy Vue 页面正常恢复。

## Changed Files

- `apps/ui/public/workbench/bridge.js`: 将同步入口改为与原三项并列的“同步”文字导航，修复 MutationObserver 重复写属性导致的空白页。
- `apps/ui/public/workbench/sync-center.js`: 保留应用壳、定位同步覆盖层，并为 legacy 路由缺少 outlet 的情况提供可切换的四项导航。
- `apps/ui/public/workbench/mobile.css`: Android 390–440 CSS px 竖屏布局、项目工作区/新建工程向导纵向堆叠、同步中心深色卡片与安全区适配；关闭横向滚动。
- `apps/ui/public/workbench/index.html`, `apps/ui/src/workbench-frontend.tsx`: 更新 workbench cache query。
- `apps/ui/test/ui-baseline.test.mjs`: 增加四路由、窄屏无横向溢出和同步导航回归断言。

## Validation

- `npm.cmd --prefix apps/ui run test:unit`: 43 passed。
- `npm.cmd run typecheck`: passed。
- `npm.cmd run lint:rust`: passed。
- `npm.cmd run test:sync-simulation`: passed；真实 TCP + 配对 + Noise + manifest apply，Desktop ↔ Android 双向。
- `npm.cmd run build:desktop`: passed；`target/release/renovel-native.exe`。
- Android arm64 debug APK 已直接 Gradle 打包并安装到 `emulator-5554`；工程、模型、提示词、同步中心和新建工程向导截图均通过，且同步页可以返回工程路由。
- 桌面 release exe 已打开并完成同步中心窗口截图。

## Artifacts

- Desktop: `target/release/renovel-native.exe`, SHA-256 `8D730E5D03BEF14945E940AB2D7AB81C37E8E205E3939774C515041C5368A5B7`。
- Android arm64 debug: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/debug/app-arm64-debug.apk`, SHA-256 `68548DBA075C3D7064FED30A0AB1BFBB2892B66F060B34CB496BB263C4E25CCE`。
- Acceptance screenshots (intentionally untracked): `.codex/ui-f-final-projects-ready3.png`, `.codex/ui-f-final-model.png`, `.codex/ui-f-final-prompt.png`, `.codex/ui-f-final-sync.png`, `.codex/ui-f-final-wizard.png`, `.codex/ui-f-route-projects.png`, `.codex/ui-desktop-sync.jpg`。

## Blockers / Risks

- Standard `npx tauri android build` 在 Windows JNI symlink 权限处停止；复制本次编译的 arm64 `.so` 后，直接 Gradle debug 组装成功并完成模拟器安装。
- 最新 release APK 重组曾遇到 Gradle 9 single-use daemon 的 loopback connection 错误；本轮已验证、可安装的交付包是 debug APK。`SyncCoordinator::new` 保留一个已有 dead-code warning，不影响构建。
- 不要提交 `.codex/` 截图、诊断脚本、APK 检查目录、运行数据或已有实验文件。

## Next Steps

若需要商店发布，再在允许 JNI symlink 或使用 CI Linux/Windows runner 的环境重跑 Tauri Android release；当前功能和 arm64 debug 验收包已完成。
