# Git Handoff

Last updated: 2026-10-09 00:00 +08:00
Project root: `D:\workspace\reNovel`
Branch: `main`
Status: ready for review
Implementation commit: `d097869` (`feat: configure reasoning depth by model capability`)

## Current Goal
让用户配置的模型按模型关键词自动识别思考深度；支持带供应商前缀的模型 ID、主流 GPT/Claude/Gemini/DeepSeek/Kimi/GLM/Qwen 模型族，并在不支持时禁止显式配置。

## Current Position
能力注册表、服务端模型保存/DTO、实际 provider 请求、React 模型页和旧工作台模型对话框已接通。模型 ID 如 `openai-codex-oauth:gpt-5.6-sol` 会匹配到 GPT 能力；未知模型保持默认并由服务端拒绝显式档位。

## Changed / Relevant Files
- `crates/capabilities/src/lib.rs`: 关键词/前缀匹配、模型族 profile、能力 registry revision 2。
- `apps/server/src/lib.rs`: reasoning 配置解析、保存校验、能力 DTO、请求参数和 DeepSeek 温度冲突处理。
- `crates/providers/src/lib.rs`: Anthropic effort 输出和按档位计算 thinking budget。
- `apps/ui/src/model-capabilities.ts`: 前端关键词识别与档位类型。
- `apps/ui/src/App.tsx`: React 模型表单与详情能力提示。
- `apps/ui/src/workbench-bridge.ts`: 旧工作台桥接、配置迁移、旧模型目录同步。
- `apps/ui/public/workbench/reasoning-config.js`: 旧模型对话框的动态思考深度控件。
- `apps/ui/public/workbench/index.html`, `apps/ui/src/workbench-frontend.tsx`: 旧工作台脚本缓存版本。
- `apps/ui/src/desktop-bundle.ts`: 配置包保留 reasoning 字段。
- `docs/rebuild-plan/MODEL_CAPABILITIES_2026-09-30.md`: 关键词匹配行为说明。

## Validation
- `cargo fmt --all -- --check` passed.
- `cargo test -p renovel-capabilities -p renovel-providers -p renovel-server --no-fail-fast` passed: 8 + 11 + 31 library tests, plus 3 server binary tests.
- `npm.cmd --prefix apps/ui run typecheck` passed.
- `npm.cmd --prefix apps/ui run build` passed.
- `npm.cmd --prefix apps/ui run test:unit` passed: 74 tests.
- `node --check apps/ui/public/workbench/reasoning-config.js` passed.
- `cargo clippy ... -- -D warnings` remains blocked by four pre-existing `collapsible_if` errors in `crates/storage/src/sync_package.rs`; changed crates compiled and targeted tests pass.

## Blockers / Risks
- No live provider calls were made; wire behavior is covered by local provider tests.
- Native visual acceptance of the injected legacy selector has not been rerun in this session.
- Existing unrelated `.codex/` acceptance artifacts remain untracked and must stay out of the commit.

## Next Steps
1. Review the staged diff for the legacy selector and service contract.
2. Optionally run native UI acceptance against a configured local model.
