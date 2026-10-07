# Project Handoff

Last updated: 2026-10-07 10:00 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: done

## Current Goal
修复 Android Release 在实机上 `Failed to fetch` 的本机 API 访问问题，验证覆盖安装的数据保留，并生成可安装的 arm64 Release 包。

## Current Position
Release 现使用标准 Tauri Android 构建；Windows Developer Mode 已启用，JNI symbolic link 预检和真实 Tauri JNI 链接均通过。Debug/Release 统一复用 D 盘工具链中的固定内部签名。Release 资源源集新增仅允许 `127.0.0.1`/`localhost` 的明文例外，解决 Android 7–16 WebView 拒绝本机 Rust API 的问题；应用范围明文仍关闭。`adb install -r` 覆盖安装后模型记录仍在，Release `/api/models` 与 `/api/templates` 均返回 200。

## Recent Actions
- 新增 `scripts/android-build.mjs`，将 SDK、NDK、Cargo、Rustup、Gradle 和 npm 缓存固定在 `.codex/toolchains`，并调用标准 `tauri android build --apk --split-per-abi --target aarch64 --ci`。
- 新增 `scripts/patch-android-release.mjs`，为 Debug/Release 注入同一内部签名，保留 Release `usesCleartextTraffic=false`，支持无环境变量的直接 Tauri 构建。
- 新增 `apps/native/src-tauri/android/release` 网络安全资源和 `scripts/android-network-security.mjs`；构建时幂等复制到生成工程的 Release source-set，并在 APK 验证中强制检查合并策略。
- 修复 Windows 旧 AppData 到 `.renovel-data` 的 SQLite 家族迁移：只有目标没有数据库时才迁移 db/WAL/SHM，并在实例锁后执行。
- 通过 Computer Use 打开 `ms-settings:developers`；注册表 `AllowDevelopmentWithoutDevLicense=0x1`，符号链接预检通过。

## Changed / Relevant Files
- `scripts/android-build.mjs`: Android Release/Debug 本地构建和签名验证。
- `scripts/patch-android-release.mjs`: 生成工程的幂等签名/Release 策略修补。
- `apps/native/src-tauri/src/host.rs`: Windows 数据迁移原子性和回归测试。
- `apps/ui/public/workbench/*`, `scripts/patch-legacy-progress.mjs`: Android 竖屏阶段轨道、场景批注和改写对比布局。
- `docs/platform/android.md`: 本地工具链、签名和构建说明。

## Validation
- `npm.cmd --prefix apps/ui run test:unit` -> 48 passed。
- `npm.cmd run typecheck` -> passed。
- `npm.cmd run lint:rust` -> passed。
- `cargo test -p renovel-native --quiet` -> 11 passed。
- `npm.cmd run test:sync-simulation` -> Desktop ↔ Android real TCP/Noise/manifest simulation passed。
- `npm.cmd run build:android:release` -> standard Tauri JNI/Gradle build passed; APK v2 signature passed.
- `adb install -r` -> Release 覆盖当前 Android 安装成功；原模型仍在。
- Release 配置导入依赖的模型/模板 API -> HTTP 200；此前的 DocumentsUI 导入路径也已验证过。

## Artifacts
- Android arm64 Release: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`
- SHA-256: `4F0A6A80F23833FF415C04D3CCCA0BF4E55552D20410100C3EC985CD9C6ED6A9`
- Internal certificate SHA-256: `9bd96c4a9f3540c540e7049b98f6d49dbe4644ec97f1ffc241f299074b819fb7`

## Blockers / Risks
- 该 APK 使用内部 Debug 证书，仅用于本地/内测；正式发布应通过环境变量提供正式 keystore，且正式证书一旦发布必须长期保留。
- 用户之前已经卸载或用不同证书包安装造成的数据无法从 Android 私有目录恢复；可从旧 Debug 包导出或通过同步/配置包重新导入。
- `.codex/` 截图、模拟器数据库、APK 检查目录和 keystore 均不应提交。

## Next Steps
1. 正式发布前设置 `RENOVEL_ANDROID_SIGNING_STORE` 等正式签名环境变量。
2. 以 `npm.cmd run build:android:release` 重新生成并验签正式包。
