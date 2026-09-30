# ADR-0001：共享 Rust 核心与两类宿主

- 状态：Accepted（PR-00 设计基线，待 PR-01 实现验证）
- 日期：2026-09-30

## 决策

React/TypeScript/Vite 只负责界面；领域服务、调度、文本、改写补丁和导出逻辑放在共享 Rust application services。Tauri command 和 Axum HTTP/SSE 都调用同一 use case/DTO。普通浏览器不假设拥有 Tauri IPC；Web 连接到同一 Rust 服务。

## 依据与边界

这是 `SPEC.md` 的新设计，Tauri 官方架构资料对应 `S01–S03`。当前没有旧源码可迁移，也没有业务代码证明该边界已实现。PR-01 必须用一个健康端点/契约测试证明两宿主的调用路径一致。

## 回滚

PR-01 只增加骨架时可删除宿主目录并恢复单一工作区；领域数据不应依赖宿主特有格式。
