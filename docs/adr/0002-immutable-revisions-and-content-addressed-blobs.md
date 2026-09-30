# ADR-0002：原文不可变、追加修订与哈希 Blob

- 状态：Accepted（PR-00 设计基线，待 PR-03 实现验证）
- 日期：2026-09-30

## 决策

原始文件和工作文本以 `SourceRevision` 追加保存；正文 Blob 用 SHA-256 校验和，可按哈希去重。写入顺序为临时 Blob → 校验 → 原子发布 → 短事务写数据库引用。任何派生结果保存 source/split/chapter revision、input hash、模型/模板快照和 runId。禁止原地覆盖旧原文或只靠可变正文坐标替换。

## 失败处理

崩溃只允许留下可延迟清理的无引用临时 Blob，不能产生数据库悬空引用。迁移先备份；不安全降级必须拒绝。

## 依据与回滚

这是 `SPEC.md` 的新设计，UI 截图和旧 JSON 没有存储证据。若实现验证失败，回滚到上一 `SourceRevision` 指针，不删除历史 Blob。
