# Project Handoff

Last updated: 2026-10-06 22:10 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: complete

## Current Goal

实现 RENovel 桌面端与 Android 端的局域网同步中心：同 Wi-Fi 发现、配对、加密传输、模板/模型/完整项目三类范围、双向预览确认和可恢复提交。

## Current Position

同步中心实现已完成，Rust 同步服务由桌面端和 Android 端共用。存储迁移为 schema 14，新增设备信任、实体版本、关联、传输进度、模板和墓碑数据；完整项目使用逻辑包和 Blob 校验后事务导入。桌面与 Android UI 均增加“同步中心”入口和手动同步流程。

## Changes

- `crates/sync/`: 同步契约、版本比较、配对、manifest/plan/report 类型与冲突规则。
- `crates/storage/src/sync_package.rs`、`crates/storage/src/lib.rs`: schema 14、同步元数据、模板、逻辑项目包、Blob 校验、原子导入、墓碑与设备信任。
- `apps/server/src/sync.rs`、`apps/server/src/lib.rs`: mDNS、TCP、Noise XXpsk3、6 位配对码、分块传输、断点记录、密钥安全存储、HTTP API 与双端集成测试。
- `apps/native/src-tauri/` 与 Android bridge: Tauri 命令、Windows/Android 身份与密钥适配、Android Wi-Fi multicast 权限/锁。
- `apps/native/tauri-plugin-android-bridge/build.rs`: 将 multicast lock 命令加入 Tauri 自动生成 ACL，修复 Android 打包时的权限解析失败。
- `apps/ui/public/workbench/sync-center.js`、`apps/ui/src/sync-center.ts`、`workbench-bridge.ts`、`bridge.js`、`mobile.css`: 可重建“同步中心”侧边栏、配对、预览、执行、取消和报告 UI。
- `scripts/sync-simulation.mjs`、`docs/adr/0008-lan-sync.md`、`docs/platform/android-lan-sync.md`: 双进程验收脚本与设计文档。

## Validation

- `cargo test --workspace --offline`: passed.
- `cargo fmt --all -- --check`: passed.
- `cargo test -p renovel-server sync::tests --offline -- --nocapture`: 2 passed，覆盖 Desktop/Android 双向真实 TCP、Noise、配对、分块和密钥隔离。
- `node scripts/sync-simulation.mjs`: passed，标记两端为 Desktop 与 Android。
- `cargo check -p renovel-native -p renovel-mobile-bridge --offline`: passed。
- `npm.cmd --prefix apps/ui run typecheck`: passed。
- `npm.cmd --prefix apps/ui run build`: passed。
- `npm.cmd --prefix apps/ui run test:unit`: 41 passed。
- 当前桌面包已重新生成：`target/release/renovel-native.exe`，SHA-256 `7027C53C4F22C948A08DE72FA435032B7943ED211837C183DB5FC2EF906338DD`。
- 当前 Android arm64 debug APK 已通过直接 Gradle 打包：`apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/debug/app-arm64-debug.apk`，SHA-256 `C791D3B84BC559B9FFBFE713A0069E7362FEC6A31D1C97C38246FDD8473DD68D`；包内含同步中心脚本和 arm64 Rust 库。

## Blockers / Risks

- 尚未在本机 Android 模拟器中执行原生 APK 的真实 UI 配对；强制的 Rust 双进程、双数据目录真实 TCP 验收已通过。后续若提供可用模拟器，可补跑 UI 层验收。
- 标准 `npx tauri android build --debug --target aarch64` 在 Windows 的 JNI symlink 步骤仍受系统权限限制；复制当前 `.so` 后运行 `gradlew.bat :app:assembleArm64Debug -x :app:rustBuildArm64Debug` 已成功完成 APK 打包。
- `SyncCoordinator::new` 仅由测试使用，编译时有一个 dead-code warning，不影响构建或测试。
- 配对前的短预握手只携带设备 ID 和一次性配对码；Noise 会话建立后所有 manifest、模型配置和 Blob 数据均加密，API Key 仅通过会话写入平台安全存储。

## Next Steps

1. 如有可用 Android 模拟器，补跑 APK 原生 UI 配对；双进程协议验收已完成。
2. 后续修复 dead-code warning 或扩展同步范围时，继续复用 `crates/sync` 契约和双进程模拟脚本。

## Notes For Next Session

- 不要提交 `.codex/` 下的运行截图/JSON 或其他已有实验文件。
- 不要在交接记录、日志、同步包或普通 JSON 中写入 API Key、Cookie、令牌或原文。
