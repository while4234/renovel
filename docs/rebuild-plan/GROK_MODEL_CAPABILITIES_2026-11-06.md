# Grok Build 模型能力核对（2026-11-06）

本次核对同时参考本机 AI2API 鉴权目录、AI2API 的 `grok-cli-oauth` 清单和 xAI 官方模型文档。模型 ID 仍以网关实际返回和账户权限为准。

| 模型 | 当前 AI2API 状态 | 思考档位 | 默认行为 | reNovel 配置 |
| --- | --- | --- | --- | --- |
| `grok-4.7` | 原清单缺失，本次补齐 | `low`、`medium`、`high`、`xhigh` | `high` | 显示思考深度选择 |
| `grok-4.7-build-fast` | Grok Build 专属变体，原清单缺失，本次补齐 | `low`、`medium`、`high`、`xhigh` | `high` | 显示思考深度选择 |
| `grok-4.6` | 已存在 | `low`、`medium`、`high`、`xhigh` | `high` | 显示思考深度选择 |
| `grok-4.5` | 已存在 | `low`、`medium`、`high` | `high` | 显示思考深度选择 |
| `grok-4.3` | 已存在 | `none`、`low`、`medium`、`high` | `low` | 显示思考深度选择 |
| `grok-4.20-multi-agent-0309` | 已存在 | `low`、`medium`、`high`、`xhigh` | 服务商默认 | 显示 effort 选择，语义是协作规模 |
| `grok-build-0.1` | 已存在 | 固定开启 | 服务商默认 | 不显示可调档位 |
| `grok-4.20-0309-reasoning` | 已存在 | 固定思考 | 服务商默认 | 不显示可调档位 |
| `grok-4.20-0309-non-reasoning` | 已存在 | 不启用思考 | 服务商默认 | 不显示可调档位 |
| `grok-3-mini`、`grok-3-mini-fast` | 已存在的兼容型号 | `low`、`high` | `high` | 显示思考深度选择 |
| `grok-4.2` | 本机目录和当前官方模型页均未发现 | 未验证 | 未验证 | 保持未知模型，不自动发送思考字段 |

AI2API 的 Grok 适配器现在只会对已核对的可调档位模型转发 `reasoning_effort`，再转换成上游使用的 `reasoning.effort`。固定思考或无思考型号会移除这个字段，避免把无效参数送到上游。

来源：

- <https://docs.x.ai/developers/models/grok-4.7>
- <https://docs.x.ai/developers/models/grok-4.6>
- <https://docs.x.ai/developers/models/grok-4.5>
- <https://docs.x.ai/developers/models/grok-4.3-latest>
- <https://docs.x.ai/developers/model-capabilities/text/reasoning>
- <https://docs.x.ai/developers/models/grok-build-0.1>
- <https://docs.x.ai/developers/models/grok-4.20-multi-agent-0309>
