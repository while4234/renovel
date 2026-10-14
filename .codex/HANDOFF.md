# Project Handoff

Last updated: 2026-10-14 15:55 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
修复合并输出统计与单格式导出，并让 Android 升级安装后继续访问原有项目配置；完成 Windows/Android 发布验证、提交和推送。

## Current Position
源代码修复已经在 origin/main。最新 Android arm64 APK 已用完整 Rust 原生库和 Release loopback 网络策略重新构建，并复制回正式输出路径。用户反馈的“项目消失”是本地 API 被 Android 明文流量策略阻断，数据目录本身未被删除。

## Recent Actions
- 在 `scripts/android-build.mjs` 增加 APK ZIP 内 `lib/arm64-v8a/librenovel_native.so` 完整性校验，拒绝 0 字节/不匹配的包。
- 补充 Android release 配置静态测试；UI Android 配置测试 4/4 通过。
- 隔离 Gradle 工程打包成功，并将有效 APK 复制到正式输出目录。
- Restart Manager 确认原输出 APK 曾被 QQ PID 36968 锁定；用户已关闭 QQ，当前无 Gradle/Java 残留进程。
- 正式目录任务随后仍偶发 `Unable to establish loopback connection`，但目录中的 APK 已是前述隔离构建的有效包。

## Changed / Relevant Files
- `scripts/android-build.mjs`: Android APK 原生库完整性校验。
- `apps/ui/test/android-release-config.test.mjs`: 发布校验回归断言。
- `apps/native/src-tauri/android/release/AndroidManifest.xml`: Release loopback 网络策略来源。
- `apps/native/src-tauri/android/release/res/xml/renovel_network_security_config.xml`: 本地 API 网络安全配置。
- `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`: 最终 arm64 APK。

## Validation
- `node --test apps/ui/test/android-release-config.test.mjs` -> 4/4 passed。
- `git diff --check`, `node --check scripts/android-build.mjs` -> passed。
- `cargo fmt --all -- --check` -> passed（此前完整修复验证已通过）。
- APK: 31,336,154 bytes; embedded native library 29,082,016 bytes; SHA-256 `B797DDC7CCDD45E344AABAC1D62E60E08B5E2657E87F747A1847D15456791C4D`。
- `apksigner verify --verbose --print-certs` -> v2 true; signer SHA-256 `9bd96c4a9f3540c540e7049b98f6d49dbe4644ec97f1ffc241f299074b819fb7`。
- APK manifest -> `usesCleartextTraffic=false`, `networkSecurityConfig` present。
- 正式 Gradle 任务仍有环境级失败：先是 QQ 文件句柄造成输出清理失败，QQ 关闭后直接重试出现 loopback connection 错误；隔离工程打包成功。

## Blockers / Risks
- 当前没有已知代码阻塞。没有连接 arm64 实体手机，无法在本轮执行真实手机安装升级验收；包签名、包名、原生库和网络策略已核对。
- `.codex/`、`assets/`、`novel/` 等运行时/诊断文件保持未跟踪，不应提交。

## Next Steps
1. 仅提交 Android 校验脚本、测试、handoff 和 Git notes。
2. 创建提交并推送 `origin/main`，确认工作树只剩既有未跟踪诊断文件。
3. 将 APK 路径和 SHA-256 交给用户安装验收。

## Notes For Next Session
- 旧包指之前完整约 30MB 正式 APK，不是 2MB 无效包；比较升级问题时以包名/签名/原生库/网络策略为准。
- 若正式 Gradle 再次锁住输出，先用 Restart Manager 查询具体持有者；不要默认归因于另一个 Codex 窗口。

