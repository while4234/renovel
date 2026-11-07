# MiMo 模型能力核对（2026-11-08）

当前官方 MiMo 文本模型是 `mimo-v2.6-flash`、`mimo-v2.6-pro` 和
`mimo-v2.6-pro-ultraspeed`。三者都使用 OpenAI 兼容 Chat/Responses 接口，
支持 `reasoning.effort` 的 `none`、`minimal`、`low`、`medium`、`high`、
`xhigh`、`max`、`ultra` 值。

官方当前行为是二态思考开关：`none` 关闭思考，其余值都会启用思考，当前不
区分实际推理强度；`minimal` 会映射为 `low`，`xhigh`、`max`、`ultra` 会
映射为 `high`。思考开启时，`temperature` 与 `top_p` 会被服务端强制为推荐
默认值，因此 RENovel 会保留配置但在请求中移除显式 temperature。

| 模型族 | RENovel 匹配方式 | 思考选项 | 默认语义 | 备注 |
| --- | --- | --- | --- | --- |
| `mimo-v2.6-flash` | 精确 ID、`mimo-v2.6` 族关键词 | `none`、`minimal`、`low`、`medium`、`high`、`xhigh`、`max`、`ultra` | 服务商默认（默认开启） | 128K 最大输出 |
| `mimo-v2.6-pro` | 精确 ID、`mimo-v2.6` 族关键词 | 同上 | 服务商默认（默认开启） | 128K 最大输出 |
| `mimo-v2.6-pro-ultraspeed` | 精确 ID、`mimo-v2.6` 族关键词 | 同上 | 服务商默认（默认开启） | 128K 最大输出 |
| 中转 `mimo-v2.5` / `mimo-v2.5-pro` | `mimo-v2.5`、`mimo-v2-5`、`mimo-v2,5` 关键词 | 同上 | 服务商默认 | 官方直连已退役，仅作为中转兼容族 |

`mimo-v2.5-asr`、`mimo-v2.5-tts` 及其变体属于语音模型，会被显式排除，不能
继承文本模型的思考控制。

## 依据

- <https://mimo.mi.com/docs/en-US/api/chat/responses>
- <https://mimo.mi.com/docs/en-US/quick-start/model>
- <https://mimo.mi.com/docs/en-US/quick-start/usage-guide/other/deep-thinking>
- <https://mimo.mi.com/docs/en-US/updates/deprecate>
