# Project Handoff

Last updated: 2026-10-18 18:55 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: paused after final automatic-rewrite desktop sampling

## Current Goal

完成自动模式并发 3、重试 3 的真实桌面验收：改写优先于场景识别和内容总结；恢复时保留已完成产物与改写队列顺序；事件面板只显示实时工作和最多三个排队项。

## Current Position

目标项目 ID `eaf276ac-6b7c-4fe8-8355-ed695e6c2e91`，176 章，自动模式、并发 3、重试 3。重建后的 `target/release/renovel-native.exe` 已启动并真实采样。最后一次暂停时 SQLite run 为 paused，仍有 5 章总结/识别待处理；当前尚未进入新的改写 ready 队列，因此本轮桌面采样验证了依赖门控、3 并发和事件过滤，但未等待到新的改写章节发布。

## Recent Actions

- 修复自动调度槽位：改写保留槽位并先于识别/总结 admission；总结模型不再在自动全量路径无条件减一。
- 修正 `scene-candidates` 查询参数为后端实际接受的 camelCase `chapterIds`。
- 改写完成栅栏只使用持久化发布状态；清理过期重试和已完成章节的本地标记。
- 事件面板过滤 completed/reused/error 和“等待重试”行，只保留运行中及最多三个 queued；持久化 chapter 状态仍通过独立事件和统计展示。
- 自动暂停/关闭后恢复：保存 `automaticRewriteQueue` 章节顺序，恢复时按保存顺序优先处理仍需改写的章节；跳过、取消改写、已发布或不再需要改写的章节从恢复队列移除。\n- 自动调度读取当前 approved scene set 作为 durable rewrite 授权；已批准章节不再因逐章候选接口短暂为空或全量响应而回到识别队列。
- 自动恢复阶段不再无条件回退到内容总结；会结合持久化队列、durable checkpoint 和桥接阶段保留最高有效阶段，并在取消时保留改写阶段标记。
- 字数分配成功、allocation groups、每个场景生成成功结果均在完成后立即写入 rewrite resume storage；发布结果由服务端 durable revision 作为最终栅栏。

## Changed / Relevant Files

- `apps/ui/src/workbench-bridge.ts`: 自动调度、恢复队列、阶段恢复、任务日志过滤、重试清理、场景级持久化。
- `apps/ui/test/workbench-execution.test.mjs`: 自动并发、恢复、场景独立重试和终态事件回归。
- `apps/ui/test/workbench.test.mjs`: 静态阶段/队列/事件面板契约回归。
- `crates/application/src/summary.rs`: 自动模式总结并发不再固定预留一个槽位。
- `apps/ui/public/workbench/assets/Progress-DLX7DR-T.js`, `apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js`, `scripts/patch-legacy-progress.mjs`: 重建后的旧版工作台资源。

## Validation

- `node --test apps/ui/test/workbench-execution.test.mjs`: 46/46 passed。
- `node --test apps/ui/test/workbench.test.mjs`: 51/51 passed。
- `cargo test -p runtime-core --lib`: 92/92 passed。
- `npm.cmd run build:desktop`: passed; final release EXE rebuilt successfully after closing the previous locked process。
- 真实桌面采样：启动后数据库出现 3 个 processing；右侧事件面板保持三个实时事件，成功/失败/等待重试历史不再堆积；暂停后状态为 paused，重启并点击开始后总结/识别继续按依赖推进。
- 依赖门控已确认：`needsRewrite` 只是目标标记；只有内容总结和场景识别都完成且候选场景可用的章节才进入改写 ready 队列。

## Blockers / Risks

- 最新构建桌面实测：从项目列表进入处于 paused/stage2 的项目后点击右下角开始，直接切换到 AI 改写；约 4 秒出现首个字数分配任务，继续观察后同时出现 3 个场景改写任务。随后已暂停采样。未宣称完成新的 30 分钟连续窗口。
- 中转站人为构造的 provider 失败仍属于外部依赖；应用侧应只依据 durable 状态和重试策略处理它。
- 跨关闭/新桥接实例的队列恢复已由 localStorage 逻辑覆盖，但没有单独的动态 execution 测试；现有静态契约、场景持久化测试和真实桌面采样覆盖主要路径。

## Next Steps

1. 如需完整验收，恢复当前暂停项目，等待至少一个改写 ready 章节进入队列，确认右下角事件先出现 AI 改写并保持章节顺序。
2. 运行一段连续监控并记录暂停/关闭重启前后的已完成改写 revision、allocation 和 scene result 是否重复调用。
3. 提交当前有意修改的 tracked files；不要把 `.codex` 临时产物、数据库、日志或小说源文件纳入提交。

## Notes For Next Session

- “开始改写”是独立单任务入口；右下角“开始/暂停”才是自动流水线恢复入口，二者不能混用。
- 改写 ready 的优先级不绕过总结/识别依赖；依赖未完成时显示场景识别或内容总结是预期门控。
- 用户要求成功事件不在实时面板长期保留，失败事件无论是否还有重试也不在实时面板长期保留；durable 状态和章节统计仍可查看。
