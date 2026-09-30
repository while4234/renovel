# ADR-0004：桌面、Web 与移动端边界

- 状态：Accepted（PR-00 设计基线，待 PR-19–22 验证）
- 日期：2026-09-30

## 决策

桌面/手机原生版在 Tauri Rust 进程内执行；Web 是认证的单用户自托管 Rust 服务，默认 loopback，客户端断开不表示远端任务停止。SQLite 属于单宿主，不允许多设备经网盘同时写同一数据库。执行宿主不能在运行中切换；本地到远端需要显式导入/迁移。

导出路径遵循平台语义：桌面系统目录选择器、Web 客户端 File System Access 或下载降级、Android content URI/SAF、iOS Files/分享。打开文件/分享成功不能冒称用户目录永久写入。

## 依据与未知

边界来自 `SPEC.md` 与 `S04–S05`、`S17–S20`。当前 Android SDK、ADB、Xcode、真机和签名不可用，均标记 `BLOCKED_PLATFORM`，不预先声称支持。
