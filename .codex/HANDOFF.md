# Project Handoff

Last updated: 2026-10-13
Project root: D:\workspace\reNovel
Branch: main

## Current goal

修复自动模式在中转站连接中断期间错误显示“开始”，优化 TXT 对短篇集/外传的章节识别，并从用户上传的全卷文本提取第五卷尾声后的独立文本。

## Current position

实现已完成，测试和构建通过。代码提交为 `9522a84`、`7ada88e`，验收记录为 `0d6d294`，已推送到 `origin/main`。自动模式现在对进度读取与工作区读取执行可取消的连接恢复重试；瞬时传输失败会查询持久化流水线状态，只有确认已终止或已完成才清理运行态，因此实际任务仍在服务端执行时继续显示“暂停”。自动调度等待重试时也保持运行态；终态 summary run 优先于滞后的 running 项目 DTO，避免 Pause 永久卡住；改写事件按操作+章节去重，重复 workspace 行只生成一次计划和发布，避免重新开始后出现重复改写。

TXT 拆分器新增 `短篇集/短篇/番外/外传` 及 `Side Story/Another Side Story/Extra Story` 前缀后的 `第N话/章/回...` 识别，并跳过集合内部重新编号造成的误报。兼容回退识别和 legacy 向导默认规则也包含“话”。用户文本的独立尾部文件已生成到 `C:\Users\RondleLiu\Downloads\全卷_第五卷尾声后_短篇与外传.txt`。

## Relevant files

- `apps/ui/src/workbench-bridge.ts`: 自动模式连接恢复、持久化运行态判定、自动调度空档保护、章节/事件去重和兼容章节回退识别。
- `scripts/patch-legacy-progress.mjs`: legacy 流水线运行态保护。
- `scripts/patch-legacy-modes.mjs`, `apps/ui/public/workbench/assets/Wizard-DMWAeO_F.js`: TXT 规则向导默认值和“话”示例。
- `crates/text/src/split.rs`: 集合章节识别、编号告警抑制和回归测试。
- `apps/ui/test/workbench-execution.test.mjs`, `apps/ui/test/workbench.test.mjs`: 连接中断和静态 bundle 回归覆盖。
- `GIT_NOTES.md`: 验收、构建和制品记录。

## Validation

- Rust workspace tests passed; UI unit suite 112/112 passed; UI typecheck and production build passed.
- `cargo fmt --all -- --check`, `git diff --check`, and `npm.cmd run release:check -- --strict` passed.
- Android arm64 release APK passed fixed signing, manifest/network policy, and `apksigner` v2 verification. Artifact: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`, SHA-256 `9272B430209E72A42FC3A2CDB85B568E28ECF64005FD60FE5880E624A29E084C`.
- Original TXT preview: 140 chapters, 22 volumes, 0 warnings. Extracted tail preview: 58 chapters, 0 warnings.

## Next steps

后续如需继续，只需从 `origin/main` 读取本交接记录。不要提交 `.codex` 诊断文件、临时脚本、`assets/`、`novel/` 等本地产物。
