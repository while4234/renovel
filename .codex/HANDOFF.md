# Project Handoff

Last updated: 2026-10-19 13:35 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
统一总结、场景识别、改写分组和改写生成四个阶段的提示词角色层级：稳定规则进入 system，章节级动态数据保留在 user，并将 systemPromptAfter 放到 system 尾部。

## Current Position
- 服务端使用内部 `PromptBundle { system, user }` 组装总结/识别请求。
- 改写分组和生成请求把 `systemPromptAfter` 追加到 system 最后，并移除 user 中重复的通用改写、输出协议和模板级分类规则。
- 窗口级 source-bound 规则、预算、原文、总结、证据和校验数据继续留在 user。
- 模板编辑器已说明后置提示词位于 system 尾部且高于 user 数据。

## Recent Actions
- 新增总结规则/识别协议/动态数据分层测试。
- 新增改写模板规则与窗口级规则不重复进入 user 的测试。
- 提交实现：`d1c3fa6 feat: separate prompt rules from dynamic context`。
- 提交 Git notes：`75d6f47 docs: record prompt role optimization`。

## Changed / Relevant Files
- `apps/server/src/lib.rs`: PromptBundle、四阶段 system/user 拼接和回归测试。
- `apps/ui/src/template-editor.tsx`: 后置 system 提示词说明。
- `GIT_NOTES.md`: 实现与验证记录。

## Validation
- `cargo test --workspace --exclude renovel-native --no-fail-fast` -> passed.
- `cargo test -p renovel-server --lib` -> 48/48 passed.
- `cargo test -p renovel-providers --lib` -> 13/13 passed.
- `cargo test -p renovel-templates --lib` -> 12/12 passed.
- `npm.cmd --prefix apps/ui run typecheck` -> passed.
- `node --test apps/ui/test/ui-baseline.test.mjs` -> 32/32 passed.
- `cargo fmt -p renovel-server -- --check` and targeted `git diff --check` -> passed.

## Blockers / Risks
- `apps/server/src/lib.rs` retains one unrelated pre-existing formatting hunk unstaged.
- Existing `.codex/` evidence and runtime artifacts remain untracked and intentionally excluded.
- Full `cargo fmt --all -- --check` still reports pre-existing `crates/storage` formatting differences outside this task.

## Next Steps
1. Review commits `d1c3fa6` and `75d6f47`.
2. If desired, run live provider probes to compare model output quality before and after the prompt layout change.

## Notes For Next Session
- `systemPromptAfter` is intentionally the final system section, so a template can override earlier application prompt text; existing response parsing and source-bound validation remain the enforcement boundary.
