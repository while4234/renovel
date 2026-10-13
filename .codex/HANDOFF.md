# Project Handoff

Last updated: 2026-10-13 20:50 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: done

## Current Goal

复现安卓端 6 个场景识别失败章节，验证长文本与并发 1 的影响，修复可复现的瞬态失败路径，并在桌面端完成成功识别。

## Current Position

桌面端新建半自动工程 `e10f267e-9f61-4cd6-a336-0323a88b0263` 已完成摘要和场景识别，6/6 章节成功，识别出 77 个场景。工程配置为半自动、并发 1，仍停在场景确认边界（stage 3），符合半自动流程。

## Recent Actions

- 从原始 TXT 提取 6 个失败章节，生成合并测试文档并写入 manifest；输出文件保留 UTF-8 编码和 SHA-256。
- 在桌面端用同一模型/模板创建测试工程，先完成摘要，再由用户继续到场景识别；最长章节约 31,863 个非空白字符。
- 观察到长章按上下文预算分片；每个分片执行主识别和复核，串行并发 1 会显著放大请求总数和耗时，但没有因长度本身失败。
- 并行代码分析确认 provider 层对 524、超时和连接中断缺少瞬态重试；UI 对中文错误文案的重试分类也不完整。
- provider 层增加一次受取消控制的瞬态重试；UI 将中文网关/连接错误和 HTTP 5xx 纳入当前阶段重试；补充 Rust 和 UI 回归测试。
- 修复后的桌面 Release 已重新构建并启动，运行中的工程状态通过 CDP 复核。

## Changed / Relevant Files

- `crates/providers/src/lib.rs`: completion 请求对 524、5xx、超时、连接中断和限流做一次瞬态重试；保留空响应重试语义。
- `apps/server/src/lib.rs`: 更新 timeout recovery 回归测试，覆盖 provider 层重试后的同一 client 恢复。
- `apps/ui/src/workbench-bridge.ts`: 将中文网关/连接错误和 HTTP 5xx 识别为可重试，并保持重试等待期间不占用活动槽位。
- `apps/ui/test/workbench.test.mjs`: 中文瞬态错误分类回归。
- `apps/ui/test/workbench-execution.test.mjs`: 半自动批量重试和等待槽位回归。
- `.codex/scene-identification-long-chapters-final.json`: 仅包含工程配置、章节状态、场景计数和源文件元数据。
- `C:\Users\RondleLiu\Downloads\renovel-scene-identification-failed-chapters.txt`: 6 章合并测试文档。

## Validation

- `npm.cmd --prefix apps/ui run test:unit` -> 121/121 通过。
- `cargo test --workspace --no-fail-fast` -> 全部 workspace 测试通过；providers 13、server 39、storage 50、runtime-core 91 等均通过。
- `cargo fmt --all -- --check`、`git diff --check` -> 通过。
- `npm.cmd run build:desktop` -> Windows Release 构建通过；`target/release/renovel-native.exe` SHA-256 `3489EF7F4146D5D9A5BF15661A62748CBAF5080A62F184A587E08237BAEBFC95`。
- 真实桌面工程 -> 6/6 summary succeeded、6/6 identification succeeded，场景数 17/19/10/16/10/5；配置 concurrency=1、processingMode=semi_automatic。

## Blockers / Risks

- 6 章串行识别耗时较长；长章会产生更多模型请求，这是吞吐代价，不是并发泄漏。
- 当前测试工程停在 stage 3 的人工确认边界，未进入改写阶段；场景识别成功已完成本任务验收。

## Next Steps

1. 用户若继续，可在 stage 3 审核场景后再启动改写。
2. 后续若要降低等待时间，应单独评估分片大小、复核次数和并发策略。

## Notes For Next Session

- 不要读取或输出模板正文、模型返回正文或导出正文；本次验收只使用状态、计数、哈希和配置元数据。
- 桌面应用启动时如需重建 Release，先停止占用 `target/release/renovel-native.exe` 的旧进程，再启动新版本并用 CDP 检查 `http://tauri.localhost/`。
