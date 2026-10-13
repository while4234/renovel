# Project Handoff

Last updated: 2026-10-13 14:05 Asia/Shanghai
Project root: D:\\workspace\\reNovel
Branch: main
Status: done

## Current Goal

让超大章节在摘要、场景识别和正文改写阶段按接近等比例的自然边界拆分，避免超过模型上下文限制，同时保留章节完整顺序并完成真实验收。

## Current Position

实现已提交为 `e0c11cf`（`fix: split oversized model chapter requests`）。共享拆分器优先选择段落/换行和句末标点，只有自然单元本身超过上限时才使用字符边界；摘要、场景识别和改写都使用同一套拆分逻辑，改写分片带有章节部分标识，发布时仍按原章节字节范围合并。

## Recent Actions

- 用上传文档派生测试文件 `C:\\Users\\RondleLiu\\Downloads\\renovel-large-chapters-test.txt` 导入桌面端，实际识别出 `第一卷 第7话 化妆品` 与 `第三卷 第10话 夏日祭典` 两章。
- 两章长度约 13k 字，改写阶段各拆为 3 个自然分片（6,000 字上限），没有因超长请求直接失败。
- 创建并选择中性模板 `中性分块测试模板`；未查看默认模板正文、模型返回正文或导出正文。
- 保持默认模型配置运行真实流程：摘要、场景识别、分片改写、合并导出全部完成。

## Changed / Relevant Files

- `crates/text/src/chunk.rs`: 共享自然边界、均衡分片实现。
- `crates/application/src/summary.rs`: 摘要/识别上下文预算和分片调度。
- `apps/server/src/lib.rs`: 改写分片、部分标签、原章节范围聚合与发布。
- `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`: 从 `e0c11cf` 构建的 arm64 APK。

## Validation

- `cargo test -p renovel-text -p runtime-core -p renovel-server` -> 通过（文本 35、runtime-core 91+集成、server 39）。
- `cargo fmt --all -- --check`、`git diff --check` -> 通过。
- UI typecheck 和针对改写/摘要阶段的回归测试 -> 通过；完整 `workbench-execution.test.mjs` 曾因无输出长时间挂起而停止，未宣称通过。
- Windows release 构建通过；`target/release/renovel-native.exe` SHA-256 `54B2C4378EA238A77A7F03F4DA59DAF4677BD536A0E1B84A28258B22B3F8F8BA`。
- Android arm64 release 构建通过，APK v2 签名校验通过；APK SHA-256 `4634778C1E1E9A5947D46CE1C530F7516D5CFA47D96B05294821D9F221B18A79`。
- 真实桌面验收项目 `d21efcde-d67d-4699-b595-85096c7b9585`：两章 `summary=succeeded`、`identification=succeeded`，两章 `rewrite=current` 且 `quality=passed`，工作台第 5 阶段完成并导出成功。

## Blockers / Risks

- none

## Next Steps

1. 用户若需要，可安装上述 Android APK 做同一文档的设备端复测。

## Notes For Next Session

- 不要查看或打印模板正文、模型返回正文、导出正文；只读取状态、计数、哈希和文件元数据。
- 工作树中可能存在既存 `.codex/` 诊断文件和无关 UI 本地改动，不要加入功能提交。
