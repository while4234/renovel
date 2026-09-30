# ADR-0005：模型能力按证据与版本绑定

- 状态：Accepted（PR-00 设计基线，待 PR-04/05 核验）
- 日期：2026-09-30

## 决策

模型能力以精确 provider scope + model ID + capability revision 保存。能力证据分为 `documented`、`provider_reported`、`request_accepted`、`manually_declared` 和 `unknown`。UI `default` 表示省略参数；`none` 只在 profile 明确允许时发送，未知模型不按名称继承能力。连接测试成功只证明本次请求被接受，不证明所有参数生效。

协议适配器分别实现 OpenAI Chat、OpenAI Responses、Anthropic Messages 的 wire shape；不会因为名称相似而跨供应商/方言重试发送正文。

## 依据与未知

模型表和官方来源见 `MODEL_CAPABILITIES_2026-09-30.md`、`S06–S15`、`S21–S23`。表格不是 live API 结果；实现和发行前必须重新核验版本、上限、网关兼容性和权限。
