# ADR-0003：文本坐标与字符计数分离

- 状态：Accepted（PR-00 设计基线，待 PR-07/08/14/15 固化）
- 日期：2026-09-30

## 决策

改写窗口和补丁边界使用保留换行的 UTF-8 工作文本 byte offset，并在 Rust 端校验边界、源 hash、窗口 hash 和不重叠；前端 UTF-16 索引不能直接作为 Rust 坐标。质量统计另用 Unicode 字素（grapheme）计数，保留空白/标点规则版本。

净新增定义为同一导出范围 `count(actual) - count(sameScopeOriginal)`；`max_tokens` 只表示模型输出预算，不冒充字数保证。中性 golden fixtures 是契约输入，生产计数版本在实现 PR 中锁定。

## 依据与回滚

这是 `SPEC.md` 与 `fixtures/character-count.golden.json` 的新设计。若计数规则需要变更，发布新算法版本并保留旧结果；不重写历史统计。
