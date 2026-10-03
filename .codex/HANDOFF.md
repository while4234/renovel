# Project Handoff

Last updated: 2026-10-03 09:15 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: Legacy workbench summary-stage guard is implemented, validated, and committed as `d5a3e80`; the Git notes and handoff update are being recorded separately.

## Current Goal
修复小说内容总结未完成就自动进入下一阶段、界面不显示失败、总结流程看起来没有调用模型的问题。

## Current Position
问题在 `apps/ui/src/workbench-bridge.ts`：`runSummary()` 原先只等待汇总 run 的终态，随后无条件发送 stage 2/3 完成事件；`start_pipeline` 也无条件把项目设置为 stage 4。汇总 run 可以是 `completed_with_issues`，但章节级总结/识别仍可能失败或没有 JSON 结果。

当前桥接层按章节读取 summary/identification 的独立状态与 JSON 载荷，只有全部章节完成才发送阶段完成事件；未完成时停留在 stage 2 或 3，发送 `pipeline-error`，并将失败状态映射为 legacy workbench 使用的 `error`。终态旧 run 若仍有未完成章节会重新调用 `/process`，避免恢复时跳过模型任务。

## Recent Actions
- 增加章节级完成/失败状态归一化和结构化载荷校验。
- 增加总结进度统计、失败消息、下一阶段推断和恢复/重试逻辑。
- 修正 `start_pipeline` 使用 `runSummary()` 返回的实际下一阶段。
- 增加 UI 合同测试，覆盖汇总状态覆盖、空载荷和失败不推进。
- 提交修复：`d5a3e80 fix: block summary pipeline advancement on incomplete chapters`。

## Changed / Relevant Files
- `apps/ui/src/workbench-bridge.ts`: 本次总结阶段修复已提交；工作区仍有另一项未提交的项目提示词配置改动，未纳入本次提交。
- `apps/ui/test/workbench.test.mjs`: 本次总结失败不推进的合同测试已提交。
- `apps/server/src/lib.rs`, `crates/application/src/settings.rs`, `apps/ui/test/ui-baseline.test.mjs`: 工作区中已有的项目提示词配置相关改动，未纳入本次修复提交。

## Validation
- `npm.cmd --prefix apps/ui run typecheck` -> passed。
- `npm.cmd --prefix apps/ui run test:unit` -> 14/14 passed。
- `npm.cmd --prefix apps/ui run build` -> passed。
- `git diff --check` and staged diff check -> passed。
- 未执行实时 provider 调用；需要桌面端真实项目确认 provider 请求、失败提示和重试。

## Blockers / Risks
- 工作区保留另一项未完成的项目提示词配置改动，不能在后续总结阶段修复提交中误纳入。
- 当前验证覆盖桥接状态机和生产构建，未替代真实 provider 端到端验证。

## Next Steps
1. 后续如需验收，启动桌面端，用一个可追踪的项目确认 `/api/summary-runs/:id/process` 被调用，并检查失败章节仍停留在 stage 2/3。
2. 继续保留提示词配置相关未提交改动，除非后续任务明确处理。

## Notes For Next Session
- 工作台入口为 `apps/ui/public/workbench`，桥接为 `apps/ui/src/workbench-bridge.ts`。
- 失败显示依赖 legacy bundle 的 `error` 状态字符串；服务端原始任务状态仍可为 `failed`。
