# Project Handoff

Last updated: 2026-10-18 14:47 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: ready_for_review

## Current Goal
完成自动模式并发 3、重试 3 的真实桌面验收：自动流水线恢复时改写优先于场景识别和内容总结，事件面板的进行中数量与实际 provider 并发一致，并保留已完成改写产物。

## Current Position
目标项目 `eaf276ac-6b7c-4fe8-8355-ed695e6c2e91` 当前保持暂停，配置为自动模式、并发 3、重试 3。最终重建的 `target/release/renovel-native.exe` 已做真实桌面采样：开始后先出现恰好 3 个改写进行中事件（字数分配/场景改写），随后保持恰好 3 个场景改写进行中事件，排队展示不超过 3 个；暂停后约 2.5 秒内进行中事件清空并回到待开始。

## Recent Actions
- 将本地 `/api/rewrite/plan` 标记为不占 provider 槽位，避免把本地字数分配误计入进行中数量。
- 在 provider 请求完成、响应校验/发布仍未完成的边界释放租约并补位，避免旧场景与新场景同时显示为进行中。
- 在场景 provider promise 全部 settle 后释放章节 admission，让后续章节及时补位；发布仍按串行持久化顺序执行。
- 移除跨章节场景完成栅栏；章节仍按小说顺序入队，章节内部仍保持字数分配完成后才能开始场景改写。
- 为暂停/开始竞态增加 execution epoch owner guard，旧执行的迟到回调不能污染新执行的队列、失败集或已发布状态。
- 事件收集器隐藏成功/失败/等待重试历史，只保留实时 provider 事件和最多三个排队事件。

## Changed / Relevant Files
- `apps/ui/src/workbench-bridge.ts`: provider 租约、章节 admission handoff、epoch 防护、自动队列和实时事件面板。
- `apps/ui/test/workbench-execution.test.mjs`: 三槽位恢复、租约补位、失败退避、场景独立重试和暂停恢复回归。
- `apps/ui/test/workbench.test.mjs`: 迟到回调不得写入新执行的静态契约回归。
- `.codex/HANDOFF.md`: 本次验收状态和后续入口。

## Validation
- `node --test apps/ui/test/workbench-execution.test.mjs` -> 49/49 passed。
- `node --test apps/ui/test/workbench.test.mjs` -> 52/52 passed。
- `cargo test -p runtime-core --lib` -> 92/92 passed。
- `npm.cmd run build:desktop` -> passed; release EXE rebuilt at `target/release/renovel-native.exe`。
- 真实桌面采样 -> 开始后进行中数量两次观察均为 3，排队最多 3；未再出现旧的 4/6 个进行中显示；暂停后的进行中列表已清空。
- 基线监控 -> 修复前已完成约 10 分钟真实桌面监控，确认并发显示、租约和状态刷新问题；本轮最终修复后的连续窗口为短时回归采样，未宣称完成额外 30 分钟窗口。

## Blockers / Risks
- 中转站人为构造的 provider 失败仍是外部依赖；应用只负责按 durable 状态和重试策略处理。
- 本次没有把 `.codex` 临时日志、数据库、截图、小说源文件或运行时凭据纳入提交。

## Next Steps
1. 提交本轮三个源码/测试文件和本 handoff；不要纳入未跟踪验收产物。
2. 如需发布前复核，可用 release EXE 重复一次暂停/开始和三槽位观察。
3. 若要满足单独的长时间窗口要求，再在当前修复构建上运行连续监控并记录 provider 请求峰值。

## Notes For Next Session
- 右下角“开始/暂停”是自动流水线入口；章节内“开始改写”是单章节独立入口，二者不能混用。
- “进行中”数量的契约是实时 provider 租约数量；本地字数分配计划和发布/持久化阶段不应额外占用显示槽位。
- 章节按小说顺序进入改写队列；改写优先级高于场景识别和内容总结；同一章节的场景仅在该章节字数分配成功后启动。