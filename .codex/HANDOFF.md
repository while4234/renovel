# Git Handoff

Last updated: 2026-10-09 10:05 +08:00
Project root: `D:\workspace\reNovel`
Branch: `main`
Status: ready for review

## Current Goal
分析并优化 gaz 第五章的改写提示词：先只删除与“场景已明确暴露时仍限制下半身描写”冲突的规则，真实测试有效后再同步模板；衣物确实遮挡的场景继续保留原有边界，不新增额外色情化规则。

## Current Position
已重建 gaz 第五章实际发送给 AI2API 的改写提示词，并用同一窗口做基线与“仅删除冲突措辞”的真实调用对比。删除后下半身具体解剖描写增加，限制性“没有完全……”表述消失；因此没有继续添加补充规则。

已将同一冲突措辞从在线 `通用NSFW-GPT` 和 `通用NSFW-GEMINI` 模板中删除并导出回模板目录。全局检查发现旧服务端清理函数还会改写分类提示词，现已删除；服务端现在把分类规则原样传入提示词。用户将重新选择并保存新模板，使项目快照显式使用新版本。

## Changed / Relevant Files
- `apps/server/src/lib.rs`: 删除所有分类提示词语义替换逻辑；保留基本的应用输出协议和模型 ID 格式归一化。
- `模板/通用NSFW-GPT.json`: 在线模板导出，revision 106；冲突措辞计数为 0。
- `模板/通用NSFW-GEMINI.json`: 在线模板导出，revision 58；冲突措辞计数为 0。

模板目录由仓库 `.gitignore` 忽略，文件已在本机按用户要求替换，但不纳入 Git 提交。

## Validation
- `cargo check -p renovel-server` passed；仅有既有 `SyncCoordinator::new` dead-code warning。
- `cargo build -p renovel-native --release` passed；桌面进程已重启，当前本地 API 正常返回模板列表。
- `cargo test -p renovel-server rewrite_system_prompt_uses_fleshout_order_and_only_generic_core --lib` passed: 1 test。
- `git diff --check` passed。
- 两个导出模板均可解析，revision 与在线 API 一致，冲突措辞 `只写原文支持的程度，` 均为 0。
- gaz 第五章真实基线/删除变体测试已保存为本地诊断文件；未把原文、提示词或模型输出写入本交接记录。

## Blockers / Risks
- gaz 当前已有项目快照仍保留创建时的旧模板快照；用户将重新选择并保存新模板后再测试，不通过代码修改旧快照内容。
- 全局扫描确认改写服务端仅剩一处 `.replace`，用于模型 ID 格式归一化，不触碰模板提示词。
- 桌面端重启故障根因已确认：Tauri 原生端把 API 绑定在随机 loopback 端口；进程被强制停止、重建期间旧 WebView 窗口仍会保留旧地址。若新进程因旧实例锁竞争而立即退出，窗口就显示 `127.0.0.1 拒绝连接`。这不是模板或数据库损坏。
- 以后重建/重启必须：先优雅关闭并确认旧 PID 消失，再构建；用 `sky.launch_app` 或显式工作目录启动；等待新 PID、窗口和 loopback API 同时就绪，并请求 `/api/templates` 验证成功后才能交付。启动失败时先保留并读取 stdout/stderr，不得把残留错误页当作已启动。
- `.codex/` 下存在大量既有验收诊断文件，均不应提交。
- `apps/ui/public/workbench/reasoning-config.js` 是既有用户修改，与本次提示词任务无关，保持不动。

## Next Steps
当前桌面端已按上述流程重新启动并验证：PID 21476、窗口标题 `Renovel`、API `127.0.0.1:2084` 返回 `/api/templates` 200。用户可在当前 gaz 项目重新执行第五章改写验证；如需让项目快照本身更新到模板 revision 106/58，再单独执行模板快照刷新流程。
