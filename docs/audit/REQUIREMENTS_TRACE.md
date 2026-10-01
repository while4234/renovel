# PR-00 需求 → PR → 测试追踪

本表从 `docs/rebuild-plan/ACCEPTANCE.md` 的 81 条验收行生成。PR-00 建立追踪；各完成 PR 的报告提供命令、退出码和证据文件。PR-23 补充了 Z01/Z02 的回归、安全和性能证据；PR-24 补充发行、恢复和最终平台边界证据。

| ID | PR | 检查点 | 计划证据/状态 |
|---|---|---|---|
| B01 | PR-00 | 技能与仓库指令 | 证据见 docs/pr/PR-00-report.md；状态：PASS（按该报告记录） |
| B02 | PR-00 | 来源区分 | 证据见 docs/pr/PR-00-report.md；状态：PASS（按该报告记录） |
| B03 | PR-01 | 双宿主同核心 | 证据见 docs/pr/PR-01-report.md；状态：PASS（按该报告记录） |
| B04 | PR-01 | 构建真实性 | 证据见 docs/pr/PR-01-report.md；状态：PASS（按该报告记录） |
| B05 | PR-02 | 移动可发现性 | 证据见 docs/pr/PR-02-report.md；状态：PASS（按该报告记录） |
| B06 | PR-02 | 响应式与主题 | 证据见 docs/pr/PR-02-report.md；状态：PASS（按该报告记录） |
| B07 | PR-03 | 原文不可变 | 证据见 docs/pr/PR-03-report.md；状态：PASS（按该报告记录） |
| B08 | PR-03 | 迁移与blob一致 | 证据见 docs/pr/PR-03-report.md；状态：PASS（按该报告记录） |
| M01 | PR-04 | 三种dialect | 证据见 docs/pr/PR-04-report.md；状态：PASS（按该报告记录） |
| M02 | PR-04 | Base URL | 证据见 docs/pr/PR-04-report.md；状态：PASS（按该报告记录） |
| M03 | PR-04 | models分页 | 证据见 docs/pr/PR-04-report.md；状态：PASS（按该报告记录） |
| M04 | PR-04 | 凭据 | 证据见 docs/pr/PR-04-report.md；状态：PASS（按该报告记录） |
| M05 | PR-05 | 默认与none | 证据见 docs/pr/PR-05-report.md；状态：PASS（按该报告记录） |
| M06 | PR-05 | 精确模型能力 | 证据见 docs/pr/PR-05-report.md；状态：PASS（按该报告记录） |
| M07 | PR-05 | Gemini策略 | 证据见 docs/pr/PR-05-report.md；状态：PASS（按该报告记录） |
| M08 | PR-05 | 采样联动 | 证据见 docs/pr/PR-05-report.md；状态：PASS（按该报告记录） |
| M09 | PR-05 | 参数与测试 | 证据见 docs/pr/PR-05-report.md；状态：PASS（按该报告记录） |
| M10 | PR-05 | 网关证据 | 证据见 docs/pr/PR-05-report.md；状态：PASS（按该报告记录） |
| T01 | PR-06 | 旧JSON双层解析 | 证据见 docs/pr/PR-06-report.md；状态：PASS（按该报告记录） |
| T02 | PR-06 | 覆盖 | 证据见 docs/pr/PR-06-report.md；状态：PASS（按该报告记录） |
| T03 | PR-06 | 重命名 | 证据见 docs/pr/PR-06-report.md；状态：PASS（按该报告记录） |
| T04 | PR-06 | 跳过 | 证据见 docs/pr/PR-06-report.md；状态：PASS（按该报告记录） |
| T05 | PR-06 | 往返 | 证据见 docs/pr/PR-06-report.md；状态：PASS（按该报告记录） |
| T06 | PR-06 | 分类引用 | 证据见 docs/pr/PR-06-report.md；状态：PASS（按该报告记录） |
| T07 | PR-06 | 不执行附件内容 | 证据见 docs/pr/PR-06-report.md；状态：PASS（按该报告记录） |
| F01 | PR-07 | 编码 | 证据见 docs/pr/PR-07-report.md；状态：PASS（按该报告记录） |
| F02 | PR-07 | 文件替换 | 证据见 docs/pr/PR-07-report.md；状态：PASS（按该报告记录） |
| F03 | PR-07 | 换行Unicode | 证据见 docs/pr/PR-07-report.md；状态：PASS（按该报告记录） |
| F04 | PR-08 | 章节规则 | 证据见 docs/pr/PR-08-report.md；状态：PASS（按该报告记录） |
| F05 | PR-08 | 结构完整 | 证据见 docs/pr/PR-08-report.md；状态：PASS（按该报告记录） |
| F06 | PR-08 | 误识别 | 证据见 docs/pr/PR-08-report.md；状态：PASS（按该报告记录） |
| F07 | PR-08 | regex边界 | 证据见 docs/pr/PR-08-report.md；状态：PASS（按该报告记录） |
| F08 | PR-09 | 向导 | 证据见 docs/pr/PR-09-report.md；状态：PASS（按该报告记录） |
| Q01 | PR-10 | 真实并发 | 证据见 docs/pr/PR-10-report.md；状态：PASS（按该报告记录） |
| Q02 | PR-10 | 运行锁 | 证据见 docs/pr/PR-10-report.md；状态：PASS（按该报告记录） |
| Q03 | PR-10 | 竞态 | 证据见 docs/pr/PR-10-report.md；状态：PASS（按该报告记录） |
| Q04 | PR-10 | 停止迟到 | 证据见 docs/pr/PR-10-report.md；状态：PASS（按该报告记录） |
| Q05 | PR-10 | 恢复 | 证据见 docs/pr/PR-10-report.md；状态：PASS（按该报告记录） |
| Q06 | PR-10 | 错误重试 | 证据见 docs/pr/PR-10-report.md；状态：PASS（按该报告记录） |
| Q07 | PR-10 | 前端断连 | 证据见 docs/pr/PR-10-report.md；状态：PASS（按该报告记录） |
| S01 | PR-11 | 总结合同 | 证据见 docs/pr/PR-11-report.md；状态：PASS（按该报告记录） |
| S02 | PR-11 | 识别原文 | 证据见 docs/pr/PR-11-report.md；状态：PASS（按该报告记录） |
| S03 | PR-11 | 长章覆盖 | 证据见 docs/pr/PR-11-report.md；状态：PASS（按该报告记录） |
| S04 | PR-11 | 子任务重试 | 证据见 docs/pr/PR-11-report.md；状态：PASS（按该报告记录） |
| S05 | PR-11 | 输出分类 | 证据见 docs/pr/PR-11-report.md；状态：PASS（按该报告记录） |
| S06 | PR-12 | 审核 | 证据见 docs/pr/PR-12-report.md；状态：PASS（按该报告记录） |
| S07 | PR-12 | 重复锚点 | 证据见 docs/pr/PR-12-report.md；状态：PASS（按该报告记录） |
| S08 | PR-12 | 部分审核 | 证据见 docs/pr/PR-12-report.md；状态：PASS（按该报告记录） |
| R01 | PR-13 | 窗口 | 证据见 docs/pr/PR-13-report.md；状态：PASS（按该报告记录） |
| R02 | PR-13 | 预算 | 证据见 docs/pr/PR-13-report.md；状态：PASS（按该报告记录） |
| R03 | PR-13 | 大目标 | 证据见 docs/pr/PR-13-report.md；状态：PASS（按该报告记录） |
| R04 | PR-14 | 补丁恒等 | 证据见 docs/pr/PR-14-report.md；状态：PASS（按该报告记录） |
| R05 | PR-14 | 坐标 | 证据见 docs/pr/PR-14-report.md；状态：PASS（按该报告记录） |
| R06 | PR-14 | 输入拒绝 | 证据见 docs/pr/PR-14-report.md；状态：PASS（按该报告记录） |
| R07 | PR-14 | 原子发布 | 证据见 docs/pr/PR-14-report.md；状态：PASS（按该报告记录） |
| R08 | PR-14 | 幂等 | 证据见 docs/pr/PR-14-report.md；状态：PASS（按该报告记录） |
| R09 | PR-15 | 字符口径 | 证据见 docs/pr/PR-15-report.md；状态：PASS（按该报告记录） |
| R10 | PR-15 | 净增 | 证据见 docs/pr/PR-15-report.md；状态：PASS（按该报告记录） |
| R11 | PR-15 | 两类重试 | 证据见 docs/pr/PR-15-report.md；状态：PASS（按该报告记录） |
| R12 | PR-15 | 不重复扩写 | 证据见 docs/pr/PR-15-report.md；状态：PASS（按该报告记录） |
| R13 | PR-15 | 历史保留 | 证据见 docs/pr/PR-15-report.md；状态：PASS（按该报告记录） |
| U01 | PR-16 | 差异准确 | 证据见 docs/pr/PR-16-report.md；状态：PASS（按该报告记录） |
| U02 | PR-16 | 长文可用 | 证据见 docs/pr/PR-16-report.md；状态：PASS（按该报告记录） |
| C01 | PR-17 | 项目独立 | 证据见 docs/pr/PR-17-report.md；状态：PASS（按该报告记录） |
| C02 | PR-17 | 失效矩阵 | 证据见 docs/pr/PR-17-report.md；状态：PASS（按该报告记录） |
| C03 | PR-17 | 目标修改 | 证据见 docs/pr/PR-17-report.md；状态：PASS（按该报告记录） |
| E01 | PR-18 | 未完导出 | 证据见 docs/pr/PR-18-report.md；状态：PASS（按该报告记录） |
| E02 | PR-18 | 同范围统计 | 证据见 docs/pr/PR-18-report.md；状态：PASS（按该报告记录） |
| E03 | PR-18 | 导出快照 | 证据见 docs/pr/PR-18-report.md；状态：PASS（按该报告记录） |
| E04 | PR-18 | 结构与品质 | 证据见 docs/pr/PR-18-report.md；状态：PASS（按该报告记录） |
| E05 | PR-18 | 安全写入 | 证据见 docs/pr/PR-18-report.md；状态：PASS（按该报告记录） |
| E06 | PR-18 | 平台位置 | 证据见 docs/pr/PR-18-report.md；状态：PASS（按该报告记录） |
| W01 | PR-19 | Web认证 | 证据见 docs/pr/PR-19-report.md；状态：PASS（按该报告记录） |
| W02 | PR-19 | SSRF | 证据见 docs/pr/PR-19-report.md；状态：PASS（按该报告记录） |
| W03 | PR-19 | 远端生命周期 | 证据见 docs/pr/PR-19-report.md；状态：PASS（按该报告记录） |
| N01 | PR-20 | 桌面证据 | 证据见 docs/pr/PR-20-report.md；状态：PASS（按该报告记录） |
| N02 | PR-21 | Android证据 | 证据见 docs/pr/PR-21-report.md；状态：PASS（按该报告记录） |
| N03 | PR-22 | 第一版平台范围记录 | PR-22 确定 Windows Web/桌面/Android 为 release gate，macOS/Linux/iOS 为 deferred；范围证据见 `docs/pr/PR-22-report.md`，平台可用深度证据见 PR-23/24 |
| Z01 | PR-23 | 安全与内容 | `scripts/pr23-regression.mjs` secret scan、Cargo/npm license metadata、dependency tree 与 Rust credential/auth tests；证据见 `docs/pr/PR-23-report.md`；PASS |
| Z02 | PR-23 | 性能证据 | Neutral fixture p95 profile、Windows Web E2E、Windows desktop native check、Android emulator install/launch/relaunch/trim timings；证据见 `docs/pr/PR-23-report.md`；PASS（observed profile, no threshold change） |
| Z03 | PR-24 | 发行与恢复 | 证据见 docs/pr/PR-24-report.md；状态：PASS（按该报告记录） |

总数：81 条；当前状态：PR-00–PR-23 的实现/回归行按对应报告闭合，PR-24 的发行与恢复闭合证据如下。

## PR-24 最终闭合证据

| 范围 | 命令/证据 | 状态 |
|---|---|---|
| 发行包与哈希 | `npm.cmd run release:check -- --strict`；`artifacts/private/renovel-0.1.0/manifest.json` 与 `SHA256SUMS.txt`（本地忽略目录） | PASS；Windows Web、Windows desktop、现有 Android arm64 APK 均列出字节数与 SHA-256 |
| 中性全流程 | `npm.cmd run test:pr24-flow`；`crates/application/tests/pr24_release_flow.rs` | PASS；导入→总结→审核→改写→对比→部分导出，10 章无损、净增 500、3 个产物，备份/恢复和 schema 12/blob 校验通过 |
| Web/Desktop gate | `npm.cmd run test:e2e`、`cargo build --release -p renovel-server`、`cargo build --release -p renovel-native`、PR-20/23 Windows 证据 | PASS（本地可用深度）；公网 TLS/DNS、签名安装包未运行 |
| Android gate | PR-21 直接 Gradle arm64 APK/emulator 生命周期证据；release:check 保留 APK 哈希 | PASS（直接 APK 可用深度）；标准 Tauri CLI symlink 为 BLOCKED_PLATFORM，SAF/Keystore UI、真机未运行 |
| 迁移/备份/恢复 | `docs/operations/migration-backup-recovery.md`；PR-23/24 临时目录 backup/restore tests | PASS；Android UI 备份恢复契约未运行 |
| 平台边界 | `docs/release/SUPPORT_MATRIX.md` | macOS/Linux/iOS 明确 DEFERRED；不可由 Windows/Android 证据替代 |
