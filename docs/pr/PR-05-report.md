# PR-05 实际交付报告：模型能力注册、参数校验与连接测试

## 结果

**状态：PASS（本 PR 范围）**

本 PR 新增了独立的 `renovel-capabilities` Rust crate。能力 profile 使用 `provider_scope + exact model ID + dialect + registry revision` 定位；未知模型只允许保守默认参数。`default`（省略参数）和显式 `none` 分开建模，temperature 明确区分可编辑、固定、不支持和未验证，max tokens/timeout 在后端统一校验。草稿、连接测试记录和已验证模型列表彼此独立。

## 变更文件

- `Cargo.toml`：将 `crates/capabilities` 加入 workspace。
- `Cargo.lock`：记录新 crate 的锁定依赖。
- `crates/capabilities/Cargo.toml`：能力 registry crate 清单。
- `crates/capabilities/src/lib.rs`：profile、证据、参数审计、draft、mock probe、连接测试结果和 verified list；包含 7 个单元测试。
- `docs/pr/PR-05-report.md`：本报告。

## 实际验证

命令均在 Windows PowerShell 中执行，Rust 使用已安装的 MSVC stable 1.97.1 toolchain。

| 命令 | 退出码 | 结果 |
|---|---:|---|
| `cargo fmt --all` | 0 | PASS |
| `cargo test -p renovel-capabilities --no-fail-fast` | 0 | PASS，7 个测试和 doctest 通过 |
| `cargo clippy -p renovel-capabilities --all-targets -- -D warnings` | 0 | PASS |
| `cargo test --workspace --exclude renovel-native --no-fail-fast` | 0 | PASS，能力、provider、storage、server、contracts 全部通过 |
| `npm.cmd run lint` | 0 | PASS，Rust fmt/UI typecheck/contract check |
| `npm.cmd run typecheck` | 0 | PASS |
| `npm.cmd run build` | 0 | PASS，server 与 Vite UI 构建 |
| `npm.cmd --prefix apps/ui run test:unit` | 0 | PASS，4 个 UI 测试 |
| `npm.cmd run test:e2e` | 0 | PASS，loopback health smoke test |
| `npm.cmd run test:unit` | 101 | BLOCKED：已有 Tauri native build 环境问题，`embed-resource` 无法发现 `rustc.exe`；不是本 PR 代码测试失败 |

### 测试覆盖

- golden 枚举序列化：`default/none/low/medium/high/xhigh/max`；默认参数序列化为空对象，避免把 default 误发成字段。
- baseline 精确 ID：GPT-5.6 Sol/Terra/Luna、GPT-6 Astra/Sol/Luna、Claude Opus 4.6/4.7/4.8/5/5.5、Kimi K3、DeepSeek Flash/Pro 和锁定的 Gemini gateway profile；未知 ID 不继承相似 profile。
- 参数约束：非法 reasoning、temperature、不支持或固定 temperature、思考与采样冲突、max tokens 0、超时范围均拒绝。
- 证据和审计：保存 requested/effective/omitted；固定 temperature、应用默认 timeout、provider default max tokens 和 unverified temperature 均有省略原因。
- 连接测试：mock probe 失败保留 draft；只有 `Passed` 结果能进入 `VerifiedModelList`，失败记录不提升为已验证。

## 未验证项 / 边界

- **UNVERIFIED**：没有用户凭据，也没有调用真实 OpenAI、Anthropic、Kimi、DeepSeek 或第三方网关；连接测试 API 仅接收中性 `ProbeOutcome`，真实 HTTP 仍由 PR-04 provider adapter 和后续业务编排调用。
- **UNVERIFIED**：模型能力表依据合同包中的 `MODEL_CAPABILITIES_2026-09-30.md` 与 SOURCES.md；来源页、具体 SDK/API 版本、第三方网关能力和实际 token 上限未在本 PR 通过 live API 重新核验。未知项保守保持 `Unknown`，没有猜测性 profile。
- **BLOCKED**：根 `npm run test:unit` 会构建 Tauri native，Windows `embed-resource-3.0.11` 仍报告 `CouldNotExecuteCommand(program not found)`；可复现的非 native workspace 测试已通过。CI Ubuntu 的 GTK 依赖失败属于既有 workflow 环境问题，未在本 PR 越界修改。
- **UNVERIFIED/FAIL（外部 CI）**：前序 GitHub Actions `CI` 在 Ubuntu 的 Tauri GTK 构建阶段因缺少 `glib-2.0` 开发包失败；这证明远程工作流尚未全绿，不代表本地能力 crate 测试失败，本 PR 未伪造通过状态。
- **NOT RUN**：浏览器截图/交互可访问性、移动端和桌面原生运行；这些不是本 PR 的验证边界。

## 迁移

无数据库或现有数据格式迁移。能力注册表是随应用版本发布的内存只读 revision `capabilities.v1 / 1`；draft 和 connection-test 记录通过 serde 类型保存时包含 capability revision，后续 registry 更新不会重写已保存的运行快照。

## 回滚

回滚为撤销本 PR 提交即可：删除 `crates/capabilities`、workspace member 和对应 lockfile 条目。没有 destructive downgrade、远程热更新或对现有 SQLite 数据的写操作；旧 provider/model 配置由调用方保留。

## 风险与审查

- profile 的 source URL 和 checkedAt 是基线证据元数据，不是实时可用性保证；代码没有把 HTTP 200 推断成参数生效。
- `deepseek-v4-pro`、Gemini gateway 和任意自定义 model 使用 `Unknown` 或锁定默认策略，避免按名称扩展能力。
- `max_output_tokens` 只有 profile 明确给出上限时才使用 profile 上限，否则使用统一请求安全上限 `1_000_000`；没有把所有模型硬编码为 128000。
- 已完成同范围自审：没有调用真实付费 API，没有写入密钥或原始用户模板，没有修改 PR-05 之外的功能代码；格式、单元测试、clippy 和 workspace 非 native 回归均通过。

## 下一 PR

PR-06：模板 CRUD、summary 设置、双层 JSON 解析、冲突策略与 V1/V2 导出。
