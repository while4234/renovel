# ADR-0007：串行 PR 与真实证据门槛

- 状态：Accepted（PR-00）
- 日期：2026-09-30

## 决策

按 PR-00 → PR-24 顺序执行；每个 PR 由同一绑定子代理完成实现、验证、修复、审查和一个 scoped commit。主代理只编排并做机械完成检查。后续 PR 不得提前实现，未执行的测试写 `NOT RUN`/`UNVERIFIED`，平台或授权缺失写 `BLOCKED`，不能用截图、文档或编译成功代替行为证据。

每份 `docs/pr/PR-XX-report.md` 必须有实际命令和退出码、未验证项、迁移、回滚、审查结果、风险和下一 PR 依赖。远程 push 由上层 pipeline 在验证后执行；本 PR 子代理不 push。

## 回滚

本 PR 仅新增合同镜像、审计、ADR、追踪和报告，使用 `git revert` 回滚；运行时 `.codex/pr-pipeline/` 保持忽略。
