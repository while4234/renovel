# 合同说明

本目录是供实现参考的本地 JSON Schema 2020-12，不是已经对所有提供商可直接发送的 response_format。不同模型的严格结构化输出支持子集不同，适配器须编译为受支持合同并在本地再次验证。

模型摘要保留旧summaryTemplate的三字段结构；场景输出只给段落ID/引用，不给可执行字节偏移；改写输出只给windowId与replacement，范围和hash由服务端计划掌握。

模板分类ID唯一性、categoryPrompts引用完整性、上下文中window集合精确相等、源hash、范围不重叠、UTF-8边界、内容边界和资源限制必须由应用验证，不能仅依赖schema。

真实用户附件不在fixtures中。legacy-safe-template.json有相同的五字段/双层JSON结构和13个中性类别，用于格式测试，不表示从用户原文改写而来。

---
