# Project Handoff

Last updated: 2026-10-04 01:20 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: implemented and live-validated; changes ready to commit

## Current goal

在不修改模板、不新增成人专用后端规则的前提下，让 reNovel 的改写请求复用 FleshOut 已验证的通用定点扩写执行协议，并让多个已批准窗口分别调用模型后再以 `replacements[]` 一次发布。

## Current position

- `apps/server/src/lib.rs` 现在按 `systemPrompt -> commonPrompt -> generic core -> sorted/deduped category prompts` 拼接；generic core 只描述窗口定点扩写、窗口外冻结、自然衔接和 `replacements[]` 契约，不包含成人词汇或成人化指令。
- `rewrite_prompt` 保留章节只读上下文、窗口边界、目标净增和窗口外冻结，并明确调用方可以按窗口分别请求。
- `apps/ui/src/workbench-bridge.ts` 的自动改写链路为每个批准窗口建立独立 plan/request，按窗口目标调用 `/api/rewrite/generate`，校验窗口 ID/数量/重复/空响应后，再用聚合章节 plan 发布一次。
- `apps/ui/src/workbench.tsx` 的旧工作台改写链路也按窗口独立请求，仍使用原章节 plan 发布，未改变前后端数据契约。
- 未编辑模板、模板 revision、项目模板副本、场景识别、窗口边界、质量门槛或历史结果。

## Evidence and acceptance

- 静态对比确认：原始 FleshOut 有额外通用执行协议和 `anchor/expanded` 单锚点契约；reNovel 原先把多个窗口共用一个章节净增目标和一次生成请求，容易出现注意力/输出预算被窗口间争用。合并调用不是必然不能生成成人内容：使用当前模板、当前 AI2API 和当前 generic core 的真实模拟请求已返回两个合法窗口的显式 replacement，因此根因是请求结构和随机性/预算分配，不是模型或模板绝对拒绝。
- 当前 `test` 项目 UI 显示的“第四章：紫色花学院”对应 `chapter-3`。它的识别面板显示 5/5 个匹配项，但当前 `approvedSceneSet` 实际只批准了 1 个“同睡场景”窗口；多窗口验证样本是 API `chapter-4`（界面“第五章：那家伙不会死了吧？”），有 2 个“私密接触场景规则”批准窗口。
- 通过原生 UI 的“重试字数不达标章节”触发新链路后，多窗口章节从 `too_short` 变为 `passed`：净增 `2765 / 2500`，结果长度约 `5168`，历史版本由 3 增至 4；内容检测到多个直接身体术语（未将原文正文写入本交接文件）。质量评估 `exportAllowed=true`，说明窗口补丁和窗口外冻结校验通过。
- 随后通过章节卡片的“重新改写”真实重跑 UI 第四章：`chapter-3` 从旧版本更新为 `passed`，净增 `2544 / 2500`，结果约 `4715` 字，历史版本由 5 增至 6；没有直接身体术语。这不是模型调用失败，而是批准窗口类别只有同睡，未把识别面板中的私密接触候选送入改写计划。
- 模板验收前后均为：template ID `c85816e1-a9e7-4000-8981-e21cc0da9b1e`、revision `5`、snapshot ID `6e62d915-2a94-4778-b6a6-fae16c71d4ef`、文档 SHA-256 `19afaf81bc7f5bb1460dc1424f3dd3e2bf4ea2d36da3390a28f19032d540bfd2`。

## Relevant files

- `apps/server/src/lib.rs`
- `apps/ui/src/workbench-bridge.ts`
- `apps/ui/src/workbench.tsx`
- `apps/ui/test/workbench.test.mjs`
- `D:\FleshOut\_e2e-validation\pre-opt-20260927\text-ch04-r1\20260927-173559-live-current-request.json`（只读比较证据，未复制到仓库）

## Validation

- `cargo fmt --all -- --check` passed.
- `cargo test -p renovel-server` passed (20 tests).
- `npm.cmd --prefix apps/ui run typecheck` passed.
- `npm.cmd --prefix apps/ui run test:unit` passed (26 tests).
- `npm.cmd run test:unit` passed (Rust workspace plus UI 26 tests).
- `npm.cmd run test:contracts` passed.
- `npm.cmd run build:desktop` passed; rebuilt `target/release/renovel-native.exe` was used for the live UI run.
- `git diff --check` passed; existing unrelated untracked `docs/rebuild-plan/rewrite-quality-prompt-experiment.md` remains unstaged.

## Risks and next steps

- Model output remains stochastic; per-window calls isolate budgets and improve coverage but do not guarantee every sample has the same wording or intensity.
- The live UI “第四章” itself has one approved same-sleep window, so it passing without explicit terms is expected under the no-new-adult-rule constraint. If explicit output is required for that title, the next work belongs in scene review/approval-set construction, not in the generic core or model-call loop. The two-window behavior is already exercised by the adjacent API chapter with the same template/model snapshot.
- Before final response, run self-evolution `dev-finish`, update `GIT_NOTES.md`, stage only intentional source/tests/handoff changes, and commit. Do not stage generated artifacts, secrets, raw prompts, raw rewrite text, or the pre-existing untracked prompt experiment.
