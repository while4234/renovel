# ADR-0006：旧模板隔离与中性 fixture

- 状态：Accepted（PR-00 设计基线，待 PR-06 验证）
- 日期：2026-09-30

## 决策

旧 JSON 只作为格式兼容输入：验证五个顶层字段、两个二次编码 JSON 和 13 个类别的结构。导入时只能隔离预览/迁移，不能将旧规则自动变成可执行生成策略。V2 用对象结构保存 schemaVersion、稳定分类 ID、扩展字段和 revision；兼容 V1 导出时明确声明元数据损失。

所有自动化测试和演示使用 `docs/rebuild-plan/fixtures/legacy-safe-template.json` 及其他中性 fixtures；不提交或执行原始外部 JSON。

## 回滚

迁移先写新 revision，导入冲突按覆盖/重命名/跳过选择，事务失败回滚且不产生空模板。保留旧外部文件供用户自行恢复。
