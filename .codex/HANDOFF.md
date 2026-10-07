# Project Handoff

Last updated: 2026-10-07 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: ready for handoff

## Current Goal
在不改动现有模板、系统破甲和通用改写规则的前提下，新增一个高召回的通用 NSFW 场景识别模板，并用 test2 十章语料做提示词上下文模拟和覆盖率复核。

## Current Position
已新增 `模板/通用NSFW-GPT-强化场景识别.json`。它保留 `通用GPT.json` 的 `breakthroughTemplate`、`summaryTemplate` 和 rewrite `commonPrompt` 原值，保留原 13 个分类 ID，并增加 8 个召回分类；旧分类改写提示和新增分类均增加了 A/B/C 证据等级、过去/事后/未遂边界约束。

## Recent Actions
- 新增 `scripts/build-nsfw-template.py`，从现有通用模板生成新文件，避免覆盖源模板。
- 新增 `scripts/simulate-nsfw-scene-coverage.py`，读取本机保存的 test2 语料，构造总结/识别上下文统计并输出逐章对比。
- 生成 `docs/rebuild-plan/nsfw-scene-coverage-report.md`：历史运行快照基线 4/10（40%）；强化模拟 8/10（80%），去除第 2 章成人模式边界候选后为 7/10（70%）。
- 用户示例“摸诡的大腿”“复仇的滋味”不在本机现存十章语料中，报告只记录可验证结论，并已在新模板中加入女性化诡异接触和复仇惩罚承接分类。

## Changed / Relevant Files
- `模板/通用NSFW-GPT-强化场景识别.json`
- `scripts/build-nsfw-template.py`
- `scripts/simulate-nsfw-scene-coverage.py`
- `docs/rebuild-plan/nsfw-scene-coverage-report.md`

## Validation
- `python scripts/simulate-nsfw-scene-coverage.py` -> 10 章；baseline 4/10；enhanced 8/10。
- Python JSON/哈希断言 -> 新模板的 system/breakthrough、summary 和 rewrite commonPrompt 与 `通用GPT.json` 保持一致；新模板 21 分类且 21 个对应 categoryPrompts。
- `python -m py_compile scripts/build-nsfw-template.py scripts/simulate-nsfw-scene-coverage.py` -> passed。
- `node scripts/run-cargo.mjs test -p renovel-templates` -> 11 passed。

## Blockers / Risks
- 这是离线规则模拟，不是重新调用外部模型；真实模型的候选数量仍需把新模板导入应用后跑一次相同 test2 批次。
- 第 2 章的候选依赖项目级成人模式确认；第 3 章按明示少女/高中生及母亲称谓排除，第 10 章按男性-only 排除。
- 工作区存在其他任务留下的已修改/未跟踪文件；提交时只暂存本次四个相关文件和本 handoff。

## Next Steps
- 复核新模板 JSON 后提交本次变更。
- 在应用中用同一 test2 批次运行真实识别，记录 provider 输出与本离线报告对比；若出现误报，优先收紧 C 级性化线索，不改动通用改写规则。
