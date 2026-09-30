# PR-00 材料清单与来源界限

## 合同镜像

源文件：`D:\fleshout\小说工具_Tauri_Rust_Codex_完整开发提示词.md`
大小：151,460 bytes
SHA-256：`6665C92C32E9C7EE4508AD9EF83339F6D478057915C94715D0E8CE4B513CBC4D`

该 Markdown 的“内嵌文件目录”列出 50 个文件。它们已按原相对路径保存到 `docs/rebuild-plan/`，并作为本 PR 的合同材料提交：

```text
README.md
CODEX_MASTER_PROMPT.md
SPEC.md
MODEL_CAPABILITIES_2026-09-30.md
UI_MAP.md
PR_PLAN.md
prs/PR-00.md
prs/PR-01.md
prs/PR-02.md
prs/PR-03.md
prs/PR-04.md
prs/PR-05.md
prs/PR-06.md
prs/PR-07.md
prs/PR-08.md
prs/PR-09.md
prs/PR-10.md
prs/PR-11.md
prs/PR-12.md
prs/PR-13.md
prs/PR-14.md
prs/PR-15.md
prs/PR-16.md
prs/PR-17.md
prs/PR-18.md
prs/PR-19.md
prs/PR-20.md
prs/PR-21.md
prs/PR-22.md
prs/PR-23.md
prs/PR-24.md
ACCEPTANCE.md
schemas/README.md
schemas/prompt-template-v2.schema.json
schemas/rewrite-response.schema.json
schemas/scene-assessment.schema.json
schemas/summary.schema.json
fixtures/chapters-mixed.txt
fixtures/character-count.golden.json
fixtures/export-statistics.golden.json
fixtures/legacy-safe-template.json
fixtures/novel-10-chapters.txt
fixtures/patch-invariants.json
fixtures/rewrite-response.example.json
fixtures/scene-assessment.example.json
fixtures/summary.example.json
fixtures/template-v2.example.json
SOURCES.md
SOURCE_AUDIT.json
PACKAGE_VALIDATION.md
```

`Get-ChildItem docs/rebuild-plan -Recurse -File` 实际计数为 50。`PACKAGE_VALIDATION.md` 的 PASS 只覆盖材料自身机械一致性，不代表应用已经实现。

## 用户附件（外部、不可提交）

| 材料 | 实际路径 | 大小 | SHA-256 | 审计事实 |
|---|---|---:|---|---|
| UI 参考包 | `C:\Users\Hi\Desktop\UI.zip` | 3,019,030 bytes | `cfe1e83e585523d3858e609f0ef475f6c2d5fc505727954cd94a8e1c44e9bdd6` | ZIP 共 26 个条目（目录 + 25 个 PNG：`UI/1.png`–`UI/25.png`）；只说明界面/状态参考。 |
| 旧模板 | `D:\fleshout\FleshOut\模版\通用NSFW.json` | 8,521 bytes | `ee9d34c1c6d8fad46f0b99650d4dcdb5608815b7e763ff523edbed5be33f5f4a` | 顶层 5 字段；`rewriteTemplate`、`identifyTemplate` 是二次编码 JSON；类别规则各 13 项。 |

旧 JSON 的实际 Node 解析结果：顶层键为 `name`、`summaryTemplate`、`rewriteTemplate`、`identifyTemplate`、`breakthroughTemplate`；二次解析后 `rewriteTemplate.categoryPrompts` 有 13 项，`identifyTemplate.categories` 有 13 项。原文不进入产品模板、fixture、日志或 CI。

## 中性测试材料

后续生成/自动化测试只能使用 `docs/rebuild-plan/fixtures/` 中的中性 TXT、JSON 和 schema。`legacy-safe-template.json` 仅保留旧五字段/二次 JSON 的格式形状和中性类别，不执行外部旧模板的规则。

## 证据分类

| 分类 | 本 PR 可证明的内容 | 不能证明的内容 |
|---|---|---|
| 源码证据 | 当前 Git 文件清单和提交历史；确认无业务源码。 | 旧应用内部实现、数据库、接口兼容性。 |
| 截图事实 | `UI_MAP.md` 对 25 张 PNG 的可见功能映射。 | 交互成功、后端锁、真实模型调用、移动适配。 |
| JSON 事实 | 顶层字段、双层编码和 13 类结构。 | 旧规则应被执行、内容安全可用、迁移已完成。 |
| 公开来源 | `SOURCES.md` 中列出的协议/平台官方文档入口。 | 当前 API 账户可用、网关参数已接受、设备构建通过。 |
| 新设计 | ADR 与 `SPEC.md` 的目标架构、数据不变量、边界。 | 已实现或已测试的产品行为。 |
