# Project Handoff

Last updated: 2026-10-04 06:05 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: implemented, live-validated, all-chapter test completed with quality failures recorded, packaging status verified

## Current goal

在不修改模板、不新增成人专用后端规则的前提下，让 reNovel 的改写请求复用 FleshOut 已验证的通用定点扩写执行协议，并让多个已批准窗口分别调用模型后再以 `replacements[]` 一次发布。

## Current position

- `apps/server/src/lib.rs` 现在按 `systemPrompt -> commonPrompt -> generic core -> sorted/deduped category prompts` 拼接；generic core 只描述窗口定点扩写、窗口外冻结、自然衔接和 `replacements[]` 契约，不包含成人词汇或成人化指令。
- `rewrite_prompt` 保留章节只读上下文、窗口边界、目标净增和窗口外冻结，并明确调用方可以按窗口分别请求。
- `apps/ui/src/workbench-bridge.ts` 的自动改写链路为每个批准窗口建立独立 plan/request，按窗口目标调用 `/api/rewrite/generate`，校验窗口 ID/数量/重复/空响应后，再用聚合章节 plan 发布一次。
- `apps/ui/src/workbench.tsx` 的旧工作台改写链路也按窗口独立请求，仍使用原章节 plan 发布，未改变前后端数据契约。
- `crates/application/src/summary.rs` 在每个识别分块后增加一次有界、独立的 `IdentificationAudit` 覆盖复核；审计结果只并入可重新定位的证据，失败时保留主识别结果。
- `apps/server/src/lib.rs` 为主识别、审计和定位修复增加通用覆盖协议，明确扫描当前/过去/回忆/事后事实并保留不连续窗口；没有加入成人专用规则。
- 未编辑模板、模板 revision 或项目模板副本；原有场景定位、窗口边界、质量门槛和历史保留契约继续有效。

## Evidence and acceptance

- 静态和真实请求对比确认：原始 FleshOut 有额外通用执行协议和 `anchor/expanded` 单锚点契约；reNovel 原先把多个窗口共用一次生成请求，且识别单次扫描会随机漏掉不连续过去事实。根因是识别覆盖不足叠加窗口间预算/注意力竞争，不是模型或模板绝对拒绝。
- 当前 `test` 项目 UI 的“第四章：紫色花学院”对应 `chapter-3`。新增审计后，真实识别结果稳定得到两个可定位的“私密接触场景规则”窗口：1808–2056 与 5794–6473；两窗口分别真实调用模型，第一轮因净增不足被质量门拒绝，第二轮通过。
- 最终真实发布结果：`chapter-3` `passed`，净增 `2808 / 2500`，结果 grapheme 计数 `4979`，API 返回非零直接身体术语计数，历史版本保留 8 条；重启后的原生 UI 显示约 5.0k 字并能滚动看到扩写窗口。
- 模板验收前后均为：template ID `c85816e1-a9e7-4000-8981-e21cc0da9b1e`、revision `5`、snapshot ID `6e62d915-2a94-4778-b6a6-fae16c71d4ef`、文档 SHA-256 `19afaf81bc7f5bb1460dc1424f3dd3e2bf4ea2d36da3390a28f19032d540bfd2`。
- 2026-10-04 扩大到 `test` 项目全部 10 章：8 章存在已批准窗口并完成真实模型调用，2 章（chapter-2、chapter-6）无可定位场景而按设计跳过。chapter-0/1/4/5/7/8/9 的本轮候选均被质量门判为 `too_short`（实际净增分别为 2334、1878、2339、1919、2242、2439、1071，目标均为 2500）；chapter-3 的两次聚合发布返回 400，旧的已通过版本仍保留（2808/2500）。这证明了全章节调用覆盖和失败隔离，但不能宣称本轮所有章节均通过。
- 本轮批准集 revision 为 14；运行期场景审核/改写历史有新增，但没有修改模板、模板 revision、项目模板副本或源文。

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
- 当前 Windows 便携 EXE：`target/release/renovel-native.exe`，SHA-256 `E495968F083E82E7F12CE7FA7B8E24EE262186BCCF3D32099E649AEF66FC9B12`，构建时间 `2026-10-04 02:29:48`；未做安装器、签名或商店包验收。
- Android 标准 Tauri 构建已编译当前 Rust/UI，但在 Windows 创建 `jniLibs` 符号链接处被系统权限阻断；随后直接 Gradle `assembleArm64Debug` 和 `--no-daemon` 均在 Gradle 启动阶段因 JVM loopback `java.net.SocketException: Invalid argument: connect` 失败。仓库现有 arm64 APK（SHA-256 `3804644C4DA0D1924271F3C0C47B4ACAAEAE4FD9CAC7530864C251172BA60F5`，时间 `2026-10-03 21:14:21`）早于本轮源码，不能标记为当前源码的已验证移动包；当前源码 `.so` 已成功交叉编译并复制到生成工程，待具备正常 Gradle/JVM loopback 的环境重新打包。
- `git diff --check` passed; existing unrelated untracked `docs/rebuild-plan/rewrite-quality-prompt-experiment.md` remains unstaged.

## Risks and next steps

- Model output remains stochastic; per-window calls isolate budgets and the identification audit improves coverage but do not guarantee identical wording on every run. The no-new-adult-rule constraint remains in force; explicitness came from the existing template category/common prompts.
- Before final response, run self-evolution `dev-finish`, stage only intentional source/tests/handoff changes, and commit. Do not stage generated artifacts, secrets, raw prompts, raw rewrite text, or the pre-existing untracked prompt experiment.
