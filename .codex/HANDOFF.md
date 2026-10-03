# Project Handoff

Last updated: 2026-10-03 22:05 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: prompt-chain investigation validated; no source changes made

## Current goal

对比 reNovel 与 D:\FleshOut 的第四章改写链路，确认 system/破甲、模板内容、类别规则、输出协议和模型参数的实际差异。

## Current position

- reNovel 的 `generate_rewrite` 已将模板 `systemPrompt` 放入最高优先级 `system` 字段，并按 `systemPrompt -> commonPrompt -> selected category prompts` 拼接；因此单纯移动“破甲”位置不能解释尺度差异。
- FleshOut 的有效请求还包含额外的静态执行协议/核心改写规则，并使用 `anchor/expanded` 局部扩写契约；reNovel 使用 `replacements[]`、窗口外原文冻结和净增目标，天然更保守。
- 原生 UI 验证：reNovel 第四章重新生成后约 2,171 -> 4,709 字，仍是中性/场景扩写；FleshOut 现有第四章约 2,100 -> 3,585 字，含成人露骨扩写。FleshOut 重新生成被批量任务卡在 1/6 后停止，未把停止结果当作新样本。
- 尚未修改源代码；若要“完全跟 FleshOut 一致”，需要先决定是只统一通用拼接器，还是连输出契约和 FleshOut 的静态执行协议一起迁移。后者会改变 reNovel 当前声明的中性、源文窗口约束设计。

## Relevant files

- `apps/server/src/lib.rs`: `rewrite_system_prompt`, `rewrite_prompt`, `generate_rewrite`。
- `crates/templates/src/lib.rs`: `breakthroughTemplate -> systemPrompt` 兼容映射。
- `crates/providers/src/lib.rs`: chat-completions 与 Responses 的 system/参数适配。
- `D:\FleshOut\reconstructed\src-tauri\src\ai_pipeline.rs`: 打包应用改写指令构造。
- `D:\FleshOut\tools\run_gaz_rewrite_via_api.py`: 第四章实测 AI2API 请求构造。
- `D:\FleshOut\_e2e-validation\pre-opt-20260927\text-ch04-r1\20260927-173559-live-current-request.json`: 已保存的有效请求快照（未复制密钥或原始凭据）。

## Validation

- 静态代码审阅：已确认两条链路的消息角色、模板段落、类别筛选、输出 JSON 契约与 provider 参数差异。
- 原生 Windows 电脑使用：已在 reNovel 和 FleshOut 的 `test` 项目触发第四章重写；reNovel 批量任务完成，FleshOut 批量任务在 1/6 后停止。
- 已检查 FleshOut 的第四章 AI2API 请求快照，system/user 长度和成人执行规则均与 reNovel 不同。

## Build artifacts

- PC: `D:\workspace\reNovel\target\release\renovel-native.exe`
  - SHA256: `3B5293571E78A4679CC394A1CBA19ED89252C2C7E9C6269348D9D7923BD04D3F`
- Android arm64 debug APK: `D:\workspace\reNovel\apps\native\src-tauri\gen\android\app\build\outputs\apk\arm64\debug\app-arm64-debug.apk`
  - SHA256: `3804644C4DA0D1924271F3C0C47B4ACAAEAE4FD9CAC7530864C251172BA60F5`

## Git and next step

Do not stage generated `target`, databases, novel files, credentials, raw prompts, or temporary request dumps. The existing untracked `docs/rebuild-plan/rewrite-quality-prompt-experiment.md` predates this investigation and was not modified. Next step, if requested: implement a centralized, redacted prompt assembler and regression tests after the user chooses whether to preserve reNovel's `replacements[]` contract or adopt FleshOut's expansion contract.


