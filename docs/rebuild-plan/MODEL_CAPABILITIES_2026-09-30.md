# 模型能力基线 · 2026-09-30

这是官方公开文档核验，不是本项目实测。没有使用用户 API Key，没有调用付费模型，没有验证任一第三方网关。实现时先更新此表并记录来源日期，再写契约测试；更高版本必须单独核验，不做“版本号更大所以字段相同”的推断。

## 1. 已核验基线

表中所有模型都另外提供应用选项“默认”，语义为不发送思考相关 override。以下枚举是显式选项，不能把其中的 none 和应用默认混用。

| 官方模型/调用 ID | 显式推理/effort 选项 | 实现要点 | 来源 |
|---|---|---|---|
| GPT-5.6 Sol / `gpt-5.6-sol`，`gpt-5.6` 是其别名 | none / low / medium / high / xhigh / max | 文档 effort 默认 medium；Responses 与 Chat 分别序列化 | S06 |
| GPT-5.6 Terra / `gpt-5.6-terra` | none / low / medium / high / xhigh / max | 独立精确 profile，不与 Sol 混用费用/上限假设 | S07 |
| GPT-5.6 Luna / `gpt-5.6-luna` | none / low / medium / high / xhigh / max | 独立精确 profile | S08 |
| GPT-6 Astra / `gpt-6-astra` | low / medium / high / xhigh / max | 无 none；temperature 不发送 | S09、S10 |
| GPT-6 Sol、Luna | none / low / medium / high / xhigh / max | 非 none 时省略 temperature 等不兼容采样参数 | S10 |
| Claude Opus 4.6 / `claude-opus-4-6` | low / medium / high / max | 显式深度使用 adaptive thinking + output_config.effort；不能给 xhigh | S11、S12 |
| Claude Opus 4.7、4.8、5、5.5 | low / medium / high / xhigh / max | 逐个精确 ID 建档；较新版本不接受旧式 manual budget；5.5 默认 effort medium，思考常开 | S11、S12 |
| Kimi K3 / `kimi-k3` | low / high / max | 默认 max、思考常开；没有 medium 或关闭；temperature 固定1.0，建议省略；不沿用 K2.x thinking 字段 | S13、S14 |
| DeepSeek V4.1 Flash / `deepseek-flash` | low / high / max；另可关闭思考 | 官方已将旧 Flash 别名路由到 V4.1 Flash；thinking 默认启用、effort 默认 high；思考模式不发送 temperature | S21、S22 |
| DeepSeek Pro / `deepseek-v4-pro` | 按端点能力和对应文档配置 | 官方当前入口仍列该 ID；未核验到官方 `deepseek-v4.1-pro`，不能擅自写成正式 ID | S21、S22 |
| Gemini（通过用户选择的兼容网关） | V1 仅“默认” | 这是本产品的锁定策略，不是“Gemini 技术上不支持思考控制” | S23 |

Claude 的 thinking 模式与 effort 不是同一字段。用户显式选择“思考深度”时，只有 profile 明确支持才组合相应模式；应用默认让 API 使用自身默认行为。temperature 的固定/不支持/思考互斥分别显示，不假装用户修改已生效。

Google 官方文档描述了 Gemini 3 的 thinkingLevel 与 Gemini 2.5 的 thinkingBudget。V1 仍按用户要求锁定默认；将来开放属于明确的新产品变更。[S23]

未核验到的模型 ID 保留手输能力，但显示“自定义/能力未验证”，只给默认参数；经人工选择受支持 profile 与连接测试后才允许显式参数。不得对用户宣称某型号不存在，只能说明尚无本次核验的官方证据。

## 2. 能力证据和冲突规则

官方精确 profile 是起点；官方 endpoint 的机器可读 capabilities 可补充它；第三方网关要绑定 providerScope。API 返回明确“不支持”立即收紧；接口未报错只说明请求被接收，不足以证明参数真实生效。

证据至少分 `documented`、`provider_reported`、`request_accepted`、`manually_declared`、`unknown`。连接测试结果单独存，不用一个 verified=true 混淆。保存 requested / effective / omitted 参数及原因，并只向用户显示脱敏版。运行快照保存能力 revision，后续更新不改变在途任务。

能力更新由随应用版本的 registry 或人工导入/确认完成；来源校验、schema 校验、预览差异、失败回滚均需要。V1 不自动从任意网页下载可执行规则，不远程热替换运行中的 profile。

## 3. 协议验收矩阵

OpenAI Chat：系统消息、模型、max token 字段、reasoning_effort、JSON/流式文本、finish_reason、usage。

OpenAI Responses：instructions/input、max_output_tokens、reasoning.effort、结构化输出设置、完整/不完整/拒绝状态、流式事件。

Anthropic：x-api-key/版本头、顶层 system、messages、max_tokens、thinking、output_config、文本内容块、stop_reason、错误和分页 models。

每一方言测试 default 字段省略、合法档位逐一、非法档位拒绝、temperature 联动、token 上限、timeout 在 HTTP 层、截断识别。不要把 SDK 的 extra_body 封装名当作供应商 wire JSON 字段。

## 4. 执行时必须补核验

确认具体 SDK/HTTP API 版本，官方模型列表可见性，max output/context 上限，思考是否计入输出预算，GPT-5.6 各参数组合的 temperature 约束，兼容网关是否支持 Responses/结构化输出，DeepSeek Pro 的实际型号归属。

上述未验证项不能用猜测填入 production profile；暂时隐藏/省略不确定参数，给出原因，并要求后续有证据后解锁。生产表不是营销模型清单。

## 5. 用户网关的关键词匹配（2026-10-09）

模型配置现在先尝试精确 profile，再按稳定的模型关键词匹配模型族，允许供应商前缀包裹真实 ID，例如 `openai-codex-oauth:gpt-5.6-sol` 仍按 GPT-5.6 Sol 处理。AI2API、LOVE、GCLI 和自定义 OpenAI 兼容网关不作为能力白名单；能力跟随模型片段匹配。

当前族 profile 覆盖 GPT、Claude Opus、Gemini、DeepSeek V4/Flash、Kimi K3、GLM 和 Qwen。未知模型、`preview`/`beta`/`experimental` 后缀和锁定默认 profile 不显示思考深度选择，服务端也拒绝保存显式档位。GCLI 的 Gemini 兼容网关通过 Chat Completions 传递选中的 effort；原生 Gemini 方言仍保持单独的锁定策略。

---
