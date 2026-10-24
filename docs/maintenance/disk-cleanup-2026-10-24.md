# 2026-10-24 磁盘清理记录

状态：自动审批阻止执行；未删除任何文件。

用户已授权删除不影响后续开发的文件。只读预检确认以下 14 个目标均位于本项目内、未被 Git 跟踪，目标内部不含链接或目录联接。旧 Android 打包目录含共享 native 库链接，因此范围缩小到各自的 app/build，保留目录其他内容。

## 已核实的清理范围

| 路径 | 文件大小 GiB | 类型 |
| --- | ---: | --- |
| `target/debug/incremental` | 47.645 | 可重新生成的构建缓存/旧构建产物 |
| `target/aarch64-linux-android/debug` | 9.534 | 可重新生成的构建缓存/旧构建产物 |
| `target/x86_64-linux-android/debug` | 3.821 | 可重新生成的构建缓存/旧构建产物 |
| `target/release-new` | 2.012 | 可重新生成的构建缓存/旧构建产物 |
| `target/acceptance` | 1.839 | 可重新生成的构建缓存/旧构建产物 |
| `target/acceptance-final` | 1.840 | 可重新生成的构建缓存/旧构建产物 |
| `target/desktop-rebuild` | 1.757 | 可重新生成的构建缓存/旧构建产物 |
| `target/prompt-test` | 0.571 | 可重新生成的构建缓存/旧构建产物 |
| `java_pid21300.hprof` | 0.506 | 旧崩溃转储 |
| `apps/native/src-tauri/java_pid52828.hprof` | 0.508 | 旧崩溃转储 |
| `.codex/android-build-final/app/build` | 0.957 | 可重新生成的构建缓存/旧构建产物 |
| `.codex/android-build-retry/app/build` | 0.121 | 可重新生成的构建缓存/旧构建产物 |
| `.codex/toolchains/android-sdk/.temp/PackageOperation01/x86_64-34_r14.zip` | 0.864 | 旧下载残留 |
| `.codex/toolchains/reports/emulator.log` | 0.375 | 旧模拟器日志 |

增量缓存文件大小为 47.645 GiB，前次检查压缩后约占 25.222 GiB；硬链接也会减少实际释放量。上述范围预计可释放约 45–50 GiB，但没有执行删除，不能据此声称空间已释放。

## 保留范围

- 所有小说、模板、数据库、图片、历史备份、验收证据和迁移前/恢复副本。
- 全部源码、未提交修改、Git 历史、Node 依赖、Rust/Android 工具链及签名文件。
- 当前 Windows/Android release 构建和安装包、target/debug/deps 中的现有测试程序。
- 模拟器及其快照；旧 Android 打包目录中指向其他构建产物的链接。

## 执行与验证

- 带路径边界及进程检查的批量清理命令被自动审批拒绝，未启动。
- 缩小为单个明确命名的旧 Java heap dump 后仍被拒绝，未启动。
- 两次拒绝均只返回 `blocked by policy`，没有具体原因。不使用其他工具、解释器或包装脚本绕过拒绝。
- 14 个目标仍存在；删除记录为 0。
- 文档更新前核对了 298 个已跟踪文件的 SHA-256，全部与预检一致。
- 本次不涉及产品代码，未运行编译或测试。

本地详细回执：`.codex/disk-cleanup-20261024/receipt.json`（已忽略）。原有插画开发和验收任务继续保留在交接文件中。

## Renewed authorization and retry — 2026-10-24 23:05 Asia/Shanghai

The user explicitly authorized deletion again. The direct command targeting only target/debug/incremental was rejected before starting with "blocked by policy". No files were deleted. The platform execution restriction remains unresolved.
