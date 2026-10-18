# Project Handoff

Last updated: 2026-10-18 15:52 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: ready_for_review

## Current Goal
修复并验收自动模式暂停后点击开始时的恢复排序：已有审批场景且需要改写的章节必须优先进入 AI 改写，不能被滞后的场景识别状态抢占；并发 3 时事件面板要显示 3 个进行中事件。

## Current Position
目标项目 `eaf276ac-6b7c-4fe8-8355-ed695e6c2e91` 已用最新 release EXE 真实复核，当前再次保持暂停。暂停后点击右下角开始，首批阶段直接为 AI 改写，没有场景识别事件；随后观察到 3 个 `（进行中）` 改写事件和最多 3 个 `（排队中）` 事件。暂停后约 2.2 秒进行中列表清空。

## Recent Actions
- 修复 `runAutomatic` 的恢复门控：已批准场景、需要改写且没有可复用发布结果的章节，即使识别状态仍为 pending/running/`succeeded_with_review`，也直接进入改写队列；未批准章节仍遵守总结→识别依赖。
- 修正自动改写、动态计划和 `update_chapter` 的候选读取，改为无 query 拉取后按章节本地过滤，规避后端对单值 `chapterIds=` 的 Vec 反序列化 400；候选全量缓存限制在单轮轮询内。
- 修复 storage 恢复 SQL：`succeeded_with_review` 不再因 Start 的 `reset_retries` 被重置为待识别。
- 保留 provider 租约释放、章节 admission handoff、epoch owner guard 和实时事件过滤，确保进行中数量与实际 provider 并发一致。

## Changed / Relevant Files
- `apps/ui/src/workbench-bridge.ts`: 自动恢复优先级、候选查询、provider 槽位和实时事件面板。
- `apps/ui/test/workbench-execution.test.mjs`: approved pending/review 状态、混合识别/改写优先级和三槽位回归。
- `apps/ui/test/workbench.test.mjs`: 候选查询契约回归。
- `crates/storage/src/lib.rs`: `succeeded_with_review` 恢复状态回归。
- `.codex/HANDOFF.md`: 当前验收状态。

## Validation
- `node --test apps/ui/test/workbench-execution.test.mjs` -> 49/49 passed。
- `node --test apps/ui/test/workbench.test.mjs` -> 52/52 passed。
- `cargo test -p renovel-storage --lib` -> 52/52 passed。
- `npm --prefix apps/ui run typecheck` -> passed。
- `npm.cmd run build:desktop` -> passed; release EXE rebuilt at `target/release/renovel-native.exe`。
- 真实桌面复核 -> 新 EXE 启动暂停项目，点右下角开始后首批为 AI 改写；没有识别事件；事件面板观察到进行中数量为 3、排队最多 3；暂停后进行中事件清空。
- 之前的 10 分钟基线监控已记录旧版并发显示/状态问题；本轮修复后的真实窗口为短时回归采样，没有宣称额外 30 分钟持续窗口。

## Blockers / Risks
- 中转站人为构造的 provider 失败仍是外部依赖；本次真实复核出现的 1 个失败属于该外部响应，未改变恢复优先级和槽位契约。
- durable `summary-runs` 聚合状态在旧 run 上可能仍显示 `processStage=identification/running`，但桥接已依据审批场景和本地恢复队列把 UI/实际自动请求切到改写；后续可单独清理聚合状态展示，不阻塞本次恢复排序修复。
- `.codex` 临时日志、数据库、截图、小说源文件和运行时凭据未纳入提交。

## Next Steps
1. 提交本轮桥接、测试和 storage 修改，保留临时验收产物不入库。
2. 如需发布前复核，可再次从暂停状态点击右下角开始，确认首批事件仍是改写且进行中=3。
3. 手动审核页仍可能存在单值 `chapterIds=` 参数风险；当前自动模式路径已绕过该问题，若要全局统一再单独改 API 查询契约。

## Notes For Next Session
- 右下角“开始/暂停”是自动流水线入口；章节内“开始改写”是单章节独立入口。
- “进行中”数量的契约是实时 provider 租约数量；本地字数分配计划和发布/持久化阶段不额外占用显示槽位。
- 章节按小说顺序进入改写队列；改写优先级高于场景识别和内容总结；同一章节的场景仅在该章节字数分配成功后启动。