# Project Handoff

Last updated: 2026-10-08 01:15 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: done

## Current Goal

优化 NSFW 模板的改写直白度，修复分类规则压过通用规则的问题，用 `gpt-5.6-sol` 对 `text2` 已审核窗口做真实并行改写验收，并导出可安装模板。

## Current Position

已完成。数据库中的 `通用NSFW-GPT` 已更新到 revision 11，`通用NSFW-GEMINI` 已更新到 revision 5。两者都保留原有 21 个分类、识别协议和通用系统破甲规则，只重写了改写阶段的成人直白度门与 8 个保守分类规则。通用门现在按观察、已有接触、已确认性交、未遂/中断、事后回忆和女性化身体恐怖六种状态选择路径；“无触碰/无性交”只限制新增动作，不禁用可见身体的具体解剖词。

`text2` 项目 settings 已绑定 GPT revision 11，历史审核集已恢复为 current（10 个可执行窗口，原先 12 条审核记录因连续窗口去重合并）。

## Changed / Relevant Files

- `scripts/update-nsfw-rewrite-directness.py`: 通过本地 API 更新两个 NSFW 模板的改写 common/category prompts，保持 21 个分类并输出 revision。
- `scripts/export-four-templates.py`: 从数据库导出通用 GPT、通用 Gemini、通用 NSFW-GPT、通用 NSFW-GEMINI 四份文件。
- `模板/通用GPT.json`
- `模板/通用Gemini.json`
- `模板/通用NSFW-GPT.json`
- `模板/通用NSFW-GEMINI.json`

## Validation

- 真实模型：AI2API `openai-codex-oauth:gpt-5.6-sol`，model id `8951187e-af18-4689-9cdd-05bef9bf10da`，对 `text2` 的 chapter-0/2/3/7/8/9 并行调用均返回成功，10 个规划窗口无 schema/transport 错误。
- revision 11 复测结果：chapter-0 生成 `乳房/臀部/大腿` 等具体词；chapter-2、3、7 为非性化女性化诡异窗口，输出了脸、肩、胸腹、腰、腿等可见部位并保持恐怖边界；chapter-8/9 输出了大腿、肩、腰、腿等与证据匹配的具体身体词，并未把被打断/未遂写成完成性交。
- 旧模板 chapter-0 的真实改写中 `乳房、乳头、阴部、阴蒂、阴道、阴茎、臀部、肉棒、大腿` 均为 0；新 revision 11 的同窗口已出现 `乳房`，证明规则生效。纯恐怖窗口没有强行凭空增加不可见乳房或性交。
- 场景识别/计划 schema 使用 `scenes + 段落锚点`，不再把旧 `categoryId/categoryName/expandDescription` 当作服务端识别响应。

## Cleanup

已删除本轮三个临时 probe 工程以及两个临时 probe 模板；`text2`、`gaz`、`test` 保留。临时工程没有发布改写结果，验收只调用 generate，不污染用户章节正文。模板目录当前只有四份用户模板 JSON（另有既存桌面 bundle 文件）。

## Blockers / Risks

- 真实模型调用受 AI2API 随机性影响；模板现在要求“证据允许时”使用具体身体词，因此纯恐怖窗口会使用可见的脸/肩/腿等身体词，而不会伪造乳房、性交或不可见器官。
- `text2` 的改写验收没有 publish，用户可在工程中继续自行发布或重跑。
- `.codex/` 运行时响应、截图、数据库备份和 APK 检查文件均未纳入提交。

## Next Steps

可直接把 `模板` 目录的四个 JSON 导入桌面或 Android；NSFW-GPT 选择 revision 11，NSFW-GEMINI 选择 revision 5。若需要安装包，桌面/Android 之前的 release 产物仍可复用；本轮只修改模板，不需要重新编译客户端。
