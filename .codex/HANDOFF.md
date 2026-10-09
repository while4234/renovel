# Git Handoff

Last updated: 2026-10-09 08:20 +08:00
Project root: `D:\workspace\reNovel`
Branch: `main`
Status: ready for review

## Current Goal
分析并优化 gaz 第五章的改写提示词：先只删除与“场景已明确暴露时仍限制下半身描写”冲突的规则，真实测试有效后再同步模板；衣物确实遮挡的场景继续保留原有边界，不新增额外色情化规则。

## Current Position
已重建 gaz 第五章实际发送给 AI2API 的改写提示词，并用同一窗口做基线与“仅删除冲突措辞”的真实调用对比。删除后下半身具体解剖描写增加，限制性“没有完全……”表述消失；因此没有继续添加补充规则。

已将同一冲突措辞从在线 `通用NSFW-GPT` 和 `通用NSFW-GEMINI` 模板中删除并导出回模板目录。为避免已有项目快照/场景规则重新带入旧措辞，服务端在改写分配与正文生成提示词组装时对持久化分类规则做同样的冲突清理；没有修改系统破甲提示词或场景识别协议。

## Changed / Relevant Files
- `apps/server/src/lib.rs`: 扩展既有分类规则冲突清理，并在改写分配/生成提示词组装时应用；补充单元测试断言。
- `模板/通用NSFW-GPT.json`: 在线模板导出，revision 106；冲突措辞计数为 0。
- `模板/通用NSFW-GEMINI.json`: 在线模板导出，revision 58；冲突措辞计数为 0。

模板目录由仓库 `.gitignore` 忽略，文件已在本机按用户要求替换，但不纳入 Git 提交。

## Validation
- `cargo check -p renovel-server` passed；仅有既有 `SyncCoordinator::new` dead-code warning。
- `cargo build -p renovel-native --release` passed；已重启桌面进程，当前本地 API 在 `127.0.0.1:3401` 正常返回模板列表。
- `cargo test -p renovel-server rewrite_prompt_removes_legacy_category_directness_vetoes --lib` passed: 1 test。
- `git diff --check` passed。
- 两个导出模板均可解析，revision 与在线 API 一致，冲突措辞 `只写原文支持的程度，` 均为 0。
- gaz 第五章真实基线/删除变体测试已保存为本地诊断文件；未把原文、提示词或模型输出写入本交接记录。

## Blockers / Risks
- gaz 当前已有项目快照仍保留创建时的旧模板快照；服务端运行时清理可阻止旧分类规则再次注入该冲突，但若要让快照元数据也显示新模板版本，需要用户后续重新生成/切换模板快照。
- `.codex/` 下存在大量既有验收诊断文件，均不应提交。
- `apps/ui/public/workbench/reasoning-config.js` 是既有用户修改，与本次提示词任务无关，保持不动。

## Next Steps
用户可在当前 gaz 项目重新执行第五章改写验证；如需让项目快照本身更新到模板 revision 106/58，再单独执行模板快照刷新流程。
