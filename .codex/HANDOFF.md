# Project Handoff

Last updated: 2026-10-07
Project root: D:\workspace\reNovel
Branch: main
Status: complete

## Current Goal

完成 RENovel 桌面端与 Android 端同步中心的跨设备入口、手机竖屏自适应，并生成可安装的 Android arm64 Release 验收包。

## Current Position

同步中心既有 Rust/协议实现保持不变；工作台导航、同步页路由切换、深色视觉一致性和窄屏布局已修复。同步页自带四项工作台导航，离开同步页后 legacy Vue 页面正常恢复。

## Changed Files

- `apps/ui/public/workbench/bridge.js`: 同步入口改为并列的“同步”文字导航，防止 MutationObserver 重复写属性造成空白页。
- `apps/ui/public/workbench/sync-center.js`: 保留应用壳，提供同步页四项路由导航和覆盖层定位。
- `apps/ui/public/workbench/mobile.css`: Android 390–440 CSS px 竖屏布局、安全区、项目工作区/向导纵向堆叠、深色同步卡片和无横向滚动。
- `apps/ui/public/workbench/index.html`, `apps/ui/src/workbench-frontend.tsx`: 更新 workbench cache query。
- `apps/ui/test/ui-baseline.test.mjs`: 增加四路由、窄屏无横向溢出和同步导航回归断言。

## Validation

- `npm.cmd --prefix apps/ui run test:unit`: 43 passed。
- `npm.cmd run typecheck`: passed。
- `npm.cmd run lint:rust`: passed。
- `npm.cmd run test:sync-simulation`: passed；真实 TCP + 配对 + Noise + manifest apply，Desktop ↔ Android 双向。
- `npm.cmd run build:desktop`: passed；桌面包已打开并进入同步中心。
- `npx.cmd tauri android build --apk --target aarch64 --ci`: Rust/Android Release 编译完成；Windows 在 JNI 符号链接步骤仍拒绝创建链接。
- 使用同一次 Tauri Release 生成的 `.so`，在项目内 Gradle 工程执行 `:app:assembleArm64Release -x :app:rustBuildArm64Release`：passed。
- Android arm64 Release APK 已安装到 `emulator-5554`，`apksigner verify` 的 v2 签名校验通过；工程页和同步中心启动截图通过。

## Artifacts

- Desktop: `target/release/renovel-native.exe`, SHA-256 `8D730E5D03BEF14945E940AB2D7AB81C37E8E205E3939774C515041C5368A5B7`。
- Android arm64 Release: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`, SHA-256 `E489A411CAF942CD8F530FD0C71171D19998C69C5D199547B2A92893D398410B`。
- Release APK 使用生成工程临时复用的本地 Android Debug 测试签名，仅适合内部安装验收；正式发布需替换正式 keystore。
- Release 截图（故意不跟踪）：`.codex/renovel-release-start2.png`、`.codex/renovel-release-sync.png`。

## Blockers / Risks

- Windows 当前系统策略仍不允许 Tauri CLI 创建 JNI symbolic link；没有修改系统策略，也没有在 C 盘安装依赖。所有 SDK、NDK、Cargo、Gradle 和 npm 缓存来自 `D:\workspace\reNovel\.codex\toolchains`。
- 生成工程里的 Release signing override 是临时构建设置，不属于源码提交；正式商店包必须使用项目正式签名证书。
- `SyncCoordinator::new` 保留一个已有 dead-code warning，不影响构建或测试。
- 不要提交 `.codex/` 截图、诊断脚本、APK 检查目录、运行数据或已有实验文件。

## Next Steps

正式发布时提供正式 Android keystore，并在允许 JNI symbolic link 的 Windows Developer Mode/CI 环境运行标准 Tauri Release；当前内部 Release APK 已生成、签名、安装并通过启动验收。
