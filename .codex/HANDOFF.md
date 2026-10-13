# Project Handoff

Last updated: 2026-10-13
Project root: D:\\workspace\\reNovel
Branch: main

## Current goal

修复超大章节在场景识别和改写请求中因模型输入上限直接失败的问题：按段落或句号等自然边界做均衡拆分，并让识别与改写使用同一套分块流程。

## Current position

实现已提交到 `e0c11cf`（`fix: split oversized model chapter requests`）。共享分块器位于 `crates/text/src/chunk.rs`，会优先选择换行、段落和句子边界，在必要时才回退到 UTF-8 字符边界；摘要、场景识别、改写分配和改写生成都已接入。改写模型请求按“第几部分”发送，发布阶段仍使用原章节字节范围聚合结果。

已从 `C:\Users\RondleLiu\Downloads\全卷.txt` 导入并检查 `第一卷 第7话 化妆品`、`第三卷 第10话 夏日祭典`：两章在 6,000 字符改写请求上限下均得到 3 个自然边界部分，部分约 4.4k 字符且覆盖完整章节。桌面向导能够识别这两章。

默认模板/模型的真实改写请求没有启动，因为该默认配置对上传内容会产生不适合执行的成人内容；没有继续查看模板或生成正文。已完成的是不读取正文的导入、分块和构建验证。

## Validation and packages

- `cargo test -p renovel-text -p runtime-core -p renovel-server` 通过：text 35、runtime-core 91 单元 + 3 pr23 + 1 pr24、server 39 lib + 3 main。
- `cargo fmt --all -- --check`、`git diff --check` 通过。
- UI typecheck 通过；已完成的 UI 回归子集 86/86 通过。完整 `workbench-execution.test.mjs` 曾长时间无输出，已停止，不能视为通过。
- Windows 桌面构建通过：`target/release/renovel-native.exe`，SHA-256 `54B2C4378EA238A77A7F03F4DA59DAF4677BD536A0E1B84A28258B22B3F8F8BA`。
- Android arm64 release 构建已成功：`apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`，30,757,750 bytes，SHA-256 `4634778C1E1E9A5947D46CE1C530F7516D5CFA47D96B05294821D9F221B18A79`；`apksigner` v2 校验通过。该 APK 是在 `e0c11cf` 代码上重新构建的。

## Relevant files

- `crates/text/src/chunk.rs`
- `crates/application/src/summary.rs`
- `apps/server/src/lib.rs`
- `crates/text/src/lib.rs`
- `GIT_NOTES.md`

## Risks and next steps

默认模板真实改写仍未执行；如需继续只能使用安全的中性模板/模型输入做端到端请求验证。完整 UI 执行测试仍需单独定位其无输出挂起。工作树中另有既存 UI/脚本改动和本地诊断文件，未纳入本次实现提交。