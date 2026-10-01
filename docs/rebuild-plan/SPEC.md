# 产品与技术规格 · V1

版本：1.0；设计基准日：2026-09-30。本文为新系统设计，不声称旧代码已具备这些能力。用户明确要求、附件结构事实、外部文档核验与设计默认值分别标记。

## 1. 输入事实、限制与默认决策

**用户要求**：Tauri + Rust；Web、手机、电脑；苹果应用取向 UI；OpenAI/Anthropic 协议；供应商/模型列表/连接测试/temperature/max tokens/timeout/思考深度；模板新建导入编辑删除导出与覆盖/重命名/跳过；TXT 工程向导；丰富拆分；自动模式与并发；500–20000 的章节新增目标；总结、场景确认、局部改写、两类重试、对比；项目独立配置与运行锁；部分导出及字数增量。

**附件事实**：UI.zip 含 1.png–25.png。旧 JSON 顶层包含 name、summaryTemplate、rewriteTemplate、identifyTemplate、breakthroughTemplate。其中 rewriteTemplate 和 identifyTemplate 是 JSON 字符串而非已解析对象；识别类别与类别改写规则各 13 个。summaryTemplate 是独立字段，不得因旧 UI 只有三个主要标签而丢失。事实定位与哈希见 SOURCES、UI_MAP。

**不能从附件得出**：源码架构、数据库结构、旧工程文件格式、现有 skill 的流程、用户真实供应商权限、移动端已有适配、真实模型连接效果。PR-00 必须补审计，不能把截图当作代码证据。

**建议默认值，不是用户已指定**：中文 UI；自动模式；并发 3，允许整数 1–30（实际并发受供应商/全局配额约束）；新增目标 1000，允许 500–20000；请求 timeout 默认 300 秒，允许 10–1800 秒；模型 max tokens 根据能力给建议值而非统一固定 128000；temperature 未知时使用默认/省略，不盲发 0.7；网络重试每个任务最多 3 次总尝试；字数质量修复最多 2 轮；保留旧有效结果。

500–20000 定义为每个“有已确认且可处理场景的章节”的净新增目标 T，不是最终章节总字数，也不是每个场景各加 T。默认合格区间为 [T, ceil(1.2T)]；上限超出记为超量警告并可进入质量修复。该容差是产品默认值，可在停止状态的项目基础配置中修改，不得掩盖用户的 T。无场景章节保持原文、增量 0，不计为字数失败。

## 2. 架构：共享界面 + 共享 Rust 核心 + 两类宿主

Tauri 使用 WebView/静态前端，不使普通浏览器自动具备原生 Rust IPC。采用以下分层是本方案的架构决策，依据为 [S01–S03]。

```text
React + TypeScript + Vite SPA（一个 UI）
          │ RuntimePort / generated DTO
          ├─ NativeTransport → Tauri Commands + 事件
          │                     └─ Rust Application Services
          └─ WebTransport → HTTPS API + SSE
                                └─ Axum → 同一 Rust Application Services
                                         │
                            Domain / Scheduler / Patch Engine
                                         │
                       SQLite + immutable blobs + SecretStore
                                         │
                       OpenAI Chat / Responses / Anthropic adapters
```

桌面和手机原生版在 Tauri Rust 进程内执行，不在移动端启动桌面 sidecar。浏览器版必须有 Rust 服务端，V1 为单用户自托管实例；不是纯静态离线网站。原生支持本地执行，亦可选择连接一个已部署的远端服务；不同运行环境数据分开，不承诺自动同步。同一工程的执行宿主不可在运行中切换；本地工程改为远端执行须显式迁移/导入，V1 不做无缝迁移。

远端执行时，任务在服务端持久化执行，客户端断开不表示任务停止；本地移动执行不承诺退到后台后持续完成整本书。V1 移动端默认前台执行、后台尽力收尾与断点恢复；系统后台能力可作后续增强，不作为无限续跑保证。[S04–S05]

建议目录：

```text
apps/ui/                  共享 SPA
apps/native/src-tauri/    Tauri thin host + 平台插件
apps/server/              Axum thin host + worker 启停
packages/contracts/       生成的 TypeScript DTO、API 合约
packages/ui/              tokens、可访问性组件
crates/domain/            不依赖 Tauri/HTTP 的实体与纯逻辑
crates/application/       use cases、权限/运行锁、事务编排
crates/storage/           SQLite repo、迁移、blob store
crates/providers/         协议与能力配置
crates/pipeline/          持久任务与工作节点
crates/text/              编码、拆分、定位、计数
crates/rewrite/           计划、补丁、校验、差异
crates/export/            导出快照与统计
fixtures/ tests/ docs/
```

建议采用 Tokio、reqwest、serde、SQLite/sqlx、Rust regex、unicode-segmentation；这些是技术选型，确切版本和移动构建可行性在 PR-00/01 核验并锁定。UI 可使用 Tailwind + 可访问性 headless primitives；查询缓存负责服务端数据，轻量 UI store 只存临时选择，不存业务真相。避免为了本项目引入 Redis、消息集群、微服务、浏览器第二套数据库或不必要 SSR。

两宿主必须调用同一 use case，不能让 HTTP 绕开原生端的验证，也不能在 React 里执行补丁。SQLite 属于单宿主，禁止多设备经网盘同时写同一数据库。采用 migration、外键、WAL、合理 busy timeout、短写事务；模型网络请求期间不持有数据库写锁。

## 3. 数据模型与修订链

核心实体：Provider / ProviderRevision；CredentialRef；ModelProfile / CapabilityProfileRevision；Template / TemplateRevision；Project / ProjectConfigRevision；SourceRevision；DocumentNode（前文、卷标题、章标题、正文等）；Chapter；SplitRevision；Paragraph；RunSnapshot；PipelineRun；Job / JobAttempt；SummaryRevision；SceneAssessmentRevision；ApprovedSceneSet；RewritePlan；PatchSet / RewriteRevision；ExportSnapshot / ExportManifest。

所有衍生结果记录 sourceRevisionId、splitRevisionId、chapterId、inputHash、相关模板/模型/能力 revision、生成/审核时间及来源 runId。UUID 与显示顺序分离；章节标题不能当主键。原始数据和历史产物采用追加修订，不做原地覆盖。内容 blob 用 SHA-256 校验并可按哈希去重，数据库保存引用。先写临时 blob → 校验并原子发布 → 事务提交引用；崩溃遗留无引用 blob 可延迟清理，不能出现数据库引用不存在文件。

每次启动都冻结有效配置：provider revision、模型 ID 与协议、参数、能力 revision、模板快照、T/容差/并发、源文与拆分版本、已确认场景版本。密钥仅是受控 CredentialRef，不复制明文。运行中修改全局模板/模型不影响旧项目快照；引用中的密钥删除/撤销必须阻止或先停止受影响任务。

最小状态分开建模：

| 层级 | 状态建议 |
|---|---|
| Run | queued / running / stopping / paused / interrupted / completed / completed_with_issues / cancelled |
| Job | queued / leased / running / retry_wait / succeeded / failed / cancelled / skipped |
| 产物有效性 | current / stale / rejected / historical |
| 质量 | unchecked / passed / too_short / too_long / structural_invalid / review_required / policy_blocked |
| 人工审核 | unreviewed / approved / rejected |

不要把“请求成功”“字数达标”“可导出”“用户审核通过”揉成一个布尔值。自动模式通过结构和质量门槛后可标为自动验收结果；仍保留用户对比、拒绝和选择历史版本的入口。

## 4. 模型与供应商管理

供应商保存显示名、protocol、base URL、认证方式、凭据引用、模型发现配置、网络/配额设置。模型配置保存供应商引用、真实 model ID、显示别名、能力 profile、用户请求参数及校验状态。不要按显示名称判断协议；同名模型在不同网关可能能力不同。

支持三种 API dialect：`openai_chat_completions`、`openai_responses`、`anthropic_messages`。这是两类兼容协议下的三种请求方言，不意味着同一个请求体可直接复用。自定义 OpenAI 兼容供应商默认 Chat Completions；官方 OpenAI 可优先 Responses；可以显式选择，禁止失败后无提示跨协议/跨供应商发送小说。

模型发现必须区分“列表成功”“模型可调用”“参数通过验证”。OpenAI 风格 GET models 和 Anthropic GET /v1/models 分别适配；后者处理 has_more / last_id / after_id 等分页，并利用有返回的 capabilities 元数据。[S15] 网关不支持列表时允许手工 model ID 后做生成测试。空列表、重复 ID、权限不足、分页循环、部分失败均有明确状态。

base URL 不做简单字符串拼接：显示最终请求地址预览；根路径、已有 /v1、自定义前缀、末尾斜杠均有测试；拒绝把完整生成 endpoint 错当 base 而重复追加，也允许用户明确配置 route override。官方 endpoint 使用预设，不从模型名称猜地址。

连接流程：填写供应商/密钥 → 拉取列表或手输 ID → 选择合法参数 → 用户点击测试 → 用中性短请求和当前选定参数验证 → 显示协议/地址（脱敏）、模型、状态、延迟、参数接收情况 → 加入“已验证可用列表”。允许另存草稿，但草稿不是已验证可用模型。测试费用提前说明；连接测试成功不等于所有任务都能成功，也不能证明网关实际尊重了未回显的参数。

统一内部请求包含 taskKind、messages、generationParams、structuredOutputContract、timeoutPolicy、requestId。适配器序列化：Responses 用 reasoning.effort 与 max_output_tokens；Chat 根据 profile 用 reasoning_effort 及 max_completion_tokens 或 max_tokens；Anthropic 用顶层 system、messages、max_tokens，并按 profile 组合 thinking 和 output_config.effort。协议字段以官方文档/契约测试为准。

UI 的 `default` 是省略参数；`none` 是模型明确允许的关闭/无推理值，二者不同。temperature 状态至少区分 editable / fixed / unsupported / unknown；思考和 temperature 的互斥由后端检查并在 UI 解释。固定参数不能显示可编辑后悄悄忽略。

max tokens 表示该模型/方言的输出上限，可能包含推理 token；不能等同于汉字长度。timeout(s) 表示单次模型请求的总期限，另有合理连接与流空闲 timeout，重试仍受任务总预算约束。不得发送不存在的 timeout JSON 参数给供应商。达到 token 上限/输出不完整必须分类，不把半截 JSON 当成功。

能力注册表必须有：profileId、providerScope、exactModelIds/可验证别名、dialect、reasoningOptions 与默认语义、thinkingMode、temperature 约束、输出字段/上限、structured-output 支持、来源 URL、checkedAt、证据等级、人工 override 与探测记录。优先使用当前端点实际返回的能力与明确拒绝信息来收紧约束；官方精确 profile 作基线；未知项保守默认。更高能力不能仅凭“HTTP 200 未报错”自动认定。

官方文档核验表见 MODEL_CAPABILITIES。新版本逐条加入 profile，禁止 `gpt-*`、`opus >= 4.6` 直接继承所有档位。第三方网关可以选择已核验兼容 profile，但标注用户声明、需要测试。Gemini V1 无论网关是否暴露思考参数，均锁定“默认（本版本策略）”，不发送相关字段；不提供任意 extra JSON 绕开产品锁定。

错误类型至少覆盖鉴权、权限、模型不存在、非法参数、速率限制、网络、DNS/TLS、timeout、context_limit、output_truncated、invalid_json、refusal、policy_blocked、upstream_5xx。重试策略见第 8 节。

## 5. 模板管理与旧 JSON 兼容

UI 保留三组主要概念：系统主提示词；场景识别；改写规则（通用指导 + 各类别规则）。另在“总结设置”高级区域编辑 summaryTemplate；不隐藏丢失。

V2 正式结构使用对象而非二次编码字符串：schemaVersion、id、name、revision、systemPrompt、summaryPrompt、identification.categories[]、rewriting.commonPrompt、rewriting.categoryPrompts{}、extensions。分类有稳定 id、名称、识别条件、启用状态和排序；删除分类时检测规则引用，并提供删除对应规则/取消；重命名不改变 id。

旧字段映射：breakthroughTemplate → systemPrompt；summaryTemplate → summaryPrompt；identifyTemplate 经第二次 JSON.parse → identification；rewriteTemplate 经第二次 JSON.parse → rewriting。逐层报错，不能把字符串当对象遍历。仅有截图没有旧 DB，V1 保证模板格式迁移，不假称旧工程可直接导入。

导入：读文件 → 大小/UTF-8/JSON/schema 校验 → 显示原始字段与规范化预览 → 内容与结构风险提示 → 用户选择冲突策略 → 事务写入 → 报告新增/覆盖/重命名/跳过/失败。旧样例的高风险规则可作为不执行的隔离数据查看；不能自动变成应用可执行策略。没有年龄/同意依据不猜测；对不允许的生成目标标为 policy_blocked，不做绕过式重试。

冲突判断优先稳定 templateId；旧格式无 ID 时，在目标模板库使用 trim + 规范化名称判断，匹配规则必须可见。覆盖：保持目标模板 id，新增 revision，旧 revision 可恢复；重命名：生成新 id 和唯一名称（2）、（3）；跳过：不写入。不允许因覆盖而重写已有项目的快照。批量导入逐项报告；单项失败不应让其他项悄悄“半成功”。

新建/复制/编辑/添加/删除/导出均支持。软删除不会破坏历史引用。默认导出 V2 JSON；兼容导出旧格式时把两个对象重新序列化为 JSON 字符串，并声明旧格式无法表达的元数据。对未知扩展字段保存于 extensions；标准编辑后可导出，不能静默丢弃。schema 不认识的敏感执行属性不生效。拒绝原型污染键、极端嵌套与超大文本，不使用 eval。

模板是数据，不可以执行 JS、shell、任意工具或网络请求。系统主提示词放在应用可控制的提示词层的前部；应用强制输出/定位/内容边界始终保留，模板不能覆盖供应商或更高层规则。用户可查看最终策略摘要和 hash，但日志默认不存全文。

## 6. 工程向导与 TXT 导入

固定六步：①导入/替换 TXT；②拆分规则与预览；③解析信息与项目命名；④模型/自动模式/并发/新增目标；⑤选择模板并冻结项目副本；⑥最终确认创建。

向导草稿可前后返回与恢复；改变前置数据会失效相应下游预览。用户可从模型选择页打开新增模型、再返回原步骤。半自动/手动不出现可点击控件；如保留路线说明，明确“尚未实现”。确认页显示文件、编码、章节/卷数、警告、模型、协议、参数、模板版本、并发、目标、执行宿主、数据存放位置。

文件支持拖拽/选择及移动系统文件选择器。原文件复制到应用管理区域，不依赖外部文件一直存在；只读保留 raw bytes + 文件名 + SHA-256。编码检测先看 BOM，再校验 UTF-8，再提供 GB18030/GBK、Big5、UTF-16LE/BE 等候选与解码预览，检测低置信度时要求用户确认。失败/替换字符要显式显示，不静默吞字。初始文件上限建议 50 MiB，作为可验证产品限制而非旧代码事实。

工作文本采用 UTF-8，但保留原换行、空白、标点及 Unicode 内容；不对正文做 NFC/NFKC、trim、行尾统一。可以对“识别用的行副本”规范化，但坐标始终指回不变文本。源文件编码/BOM与原始 bytes 独立保存，默认导出 UTF-8 时明确不声称原编码字节完全复原。

项目创建前换文件只使向导派生数据失效；项目创建后换源文件/重拆分必须停止任务、二次确认并建立新的 SourceRevision / SplitRevision，保留历史源和产物，旧衍生物不得混入新源输出。禁止使用原 chapterId 强行套新章节。

第 1 个流水线阶段“书籍拆分”展示向导已经确认的拆分版本，不再偷偷重拆一次。

## 7. 章节拆分引擎

内置预设由多条规则与评分组合，不靠一条万能 regex。覆盖：第1章/第一章/第壹佰章/全角数字；章、回、节；Chapter 1/CHAPTER ONE/Chapter IV/Ch. 12；Volume/Book/Part 与第一卷/上卷/下卷；卷内重置章号；卷章同一行；序章/楔子/引子/后记/番外；可选短数字标题。英文数字单词和罗马数字需在标题边界内解析，不能在正文任意匹配。

标题允许常见空白/括号/破折号/冒号，但有最大合理行长与行首边界；纯数字规则默认谨慎，日期、金额、正文对话不应大量误切。目录区的密集标题、与后文重复标题、正文长度分布结合评分；疑似目录只提示与可配置排除，不擅删正文。

DocumentNode 必须覆盖全书文本且无重叠/缺口。卷章同一行可以是带两类结构元数据的单个受保护标题节点，不能为卷和章复制同一行导致导出重复。卷标题是结构节点，默认不作为独立 AI 处理章；卷后正文在第一章之前不能丢失，保留为卷前文节点。首章前言与末尾内容可保留为受保护节点；序章是否是叙事章基于预设与预览选择，不统一丢掉。无标题时支持用户确认“整文件作为一章”，不能生成空工程。

预览展示卷/章数、标题、行号、字符量、起止片段、使用规则、置信提示以及异常：重复/倒序/跳号、空章、超短/超长章、疑似目录、未识别头尾。用户确认后保存 splitConfig + 完整边界 + 源 hash，使重开工程可复现。

自定义 regex 使用 Rust regex 语法，支持命名捕获如 title/index/volume 与多行模式；拒绝零长度匹配。语法校验和预览使用同一 Rust 实现，不使用浏览器另一套 JS regex。Rust regex 不支持 look-around/backreferences，因此 UI 必须明确语法限制，旧 PCRE 表达式不能假称兼容。[S16] 限制模式长度/编译资源/匹配数量/输入长度；在后台任务执行并支持取消，不能冻结 UI。

## 8. 持久任务、停止与重试基础

每个项目同一时刻只能有一个写入型 run，涵盖总结、识别、重新生成、改写和质量修复；跨项目可并行但受全局与供应商配额。导出是独立只读快照，可在处理过程中运行。并发 N 指实际在途模型请求数，不是每章节再内部开 N 倍；章节按顺序派发、允许乱序完成，UI 始终按章节顺序显示。

任务启动事务：检查项目 unlocked → 创建 RunSnapshot → 插入 Job → 设置 activeRun。调度从数据库领取任务并持有 lease/fencing token；退出和崩溃后检测过期 lease，标记 interrupted / 可恢复。前端、窗口、页面刷新不是任务真相来源。

“停止”：立即停止派新任务，取消/终止本地在途请求，状态保持 stopping；已原子提交结果保留，未完成流只作调试草稿，不进入正文。所有 worker 已结束或被 fence 后才进入 paused 并释放配置锁。取消请求不能保证供应商停止计算/不收费；迟到响应必须因 run generation、lease token 或 snapshot 不一致被拒绝。提供明确“停止中”反馈，不允许点击停止就立刻改配置并让旧响应落库。

“继续”：在兼容快照下仅调度未成功项；配置已变时创建新 run，新输入 hash 与过期结果分开。主动重新生成新建 attempt epoch，并非复用成功任务键。Job idempotencyKey 至少包含 source/split/chapter/stage/inputHash/生成代际。请求可以 at-least-once，最终产物发布采用唯一约束 + CAS 防止重复。

重试：网络/408/429/部分 5xx 使用指数退避与抖动，遵守 Retry-After；默认每任务最多 3 次总尝试并受时间/费用预算。401/403、参数不合法、上下文超限、政策拒绝不盲重试；修复配置后显式新运行。供应商 rate-limit 同时考虑并发、RPM、TPM；记录未知 token 估算和真实返回 usage，不能把推理 token 重复加总。费用无可靠单价时只展示 token，不编造金额。

事件使用持久 eventSeq，客户端断线按游标补读或重新取状态快照；进度以真实任务状态计数，不用计时器伪造百分比。日志包含阶段、章节、attempt、错误码、耗时、脱敏请求标识；默认不含小说原文、完整提示词、reasoning_content 和密钥。不要展示或要求模型提供私有思维链，用户只配置深度与查看正常输出。

## 9. 总结和场景识别

第一阶段建议采用两个可单独重试的子任务，避免破坏旧 summaryTemplate 的固定返回结构：

A. 章节总结：读取完整章节（超长时分块），输出 characters: string[]、keyEvents: string[]、plot: string；只基于原文，不续写或扩写。空结果要明确而非捏造人物。

B. 场景识别：直接读取原文段落和识别规则，可以参考 A 的摘要，但不能仅根据摘要识别。输出 categoryId、证据片段、原文段落 ID、时间/范围信息、可选置信分数。置信分数仅作提示，不当校准概率。

长章节采用“分块抽取 → 合并总结”；每块绑定完整覆盖范围，允许有限上下文重叠并按证据坐标去重。reduce 阶段不能凭空补事实。场景定位必须回到原文；未知坐标/找不到证据标记 review_required。请求前计算/估算 prompt+正文+输出+推理预算，不因 context_limit 静默截断后半章。

各章默认独立使用原文与冻结模板，可按顺序派发并发处理。不要引入“必须等待前章 AI 摘要才可总结”的隐式依赖；确需跨章设定时只使用明确冻结且已审核的上下文，并记录依赖，V1 默认关闭该增强。

支持启动/停止、重试失败章、单章重新生成、查看历史摘要和导出总结。一个章的总结成功但识别失败时，重试只补失败子任务，不重复付费总结。重新生成后先保留旧有效摘要，再确认新版本；其对应场景确认和改写需重新核对。

结构化输出优先使用该模型已确认支持的 schema 模式，否则用 JSON 指令 + 本地验证。只解析最终文本内容块，不解析 reasoning 字段。V1 的格式修复/质量修复用重新构建的独立请求（原输入 + 当前候选/校验错误作为数据），不把删掉 reasoning 字段的旧 assistant 消息冒充完整多轮历史；未来加入有供应商保留式思考要求的多轮会话时，另做协议专属历史适配，不能借此展示私有思考内容。至多一次受预算约束的格式修复；拒绝、截断、空答案独立处理，不能统一用“再试直到过”掩盖。

## 10. 待处理章节与场景审核

进入审核页可查看总结成功的章节；默认推荐全书总结后审核，同时允许用户明确选择“先处理已完成部分”。失败/未总结章节可暂不处理，并在导出中保留原文。部分处理仍遵守单项目单写入 run：先停止并释放当前运行锁，再启动这批已审核章节的改写，不在后台悄悄同时跑两个阶段。列表按卷/章展示，可按含场景、未确认、失败筛选。

每个场景显示类别、证据及原文高亮、起止段落/位置；用户可确认/驳回、变更类别、合并重复场景、调整原文范围，或返回上一阶段重新生成。调整范围只更改允许修改区，不编辑正文。未经确认或无法唯一定位的场景不进入改写。

模型不能自行决定最终字节偏移。先返回可信段落 ID 与引用；Rust 在对应原文范围内唯一匹配并计算 UTF-8 byte offsets。若同文重复，以段落 ID + 前后锚点限定；仍不唯一则要求审核，不全局 replace。所有范围用左闭右开 [startByte,endByte)，须在 UTF-8/字素边界，且属于当前 sourceRevision。

重叠范围或字节端点严格相接的场景可合并为一个 rewrite window，保留多个 categoryId；两个窗口之间只要存在未批准的字节（即使只有空白或换行），也不能自动把间隙并入可编辑范围。需要扩大时先由用户重新批准。所有可编辑范围仅属于当前章正文，不跨越卷/章标题、受保护前后文或其他章节；相隔较远场景不为凑字数合并整章。规则有冲突时显示冲突并要求处理，不能默默选一个。审核确认保存 ApprovedSceneSet revision。

## 11. 改写核心：规划窗口、生成补丁、程序替换

### 11.1 选择理由与边界

整章重写无法通过提示词保证其余句子不变；只拿摘要写作又缺少准确位置。本方案选择原文锚定的局部 replacement。确定性保证仅适用于“已批准范围之外不变”；范围内的人物/文风/情节一致性仍依赖模型、验证和人工对比，不能宣称数学上保证作者风格不变。

### 11.2 执行步骤

1. 读取不可变原章、已确认场景、总结与模板快照。无场景直接 skipped_no_scene，原文照用。
2. Rust 合并重叠范围，生成 RewritePlan。每个 window 固定 windowId、categoryIds、原文范围、expectedOriginalHash、可编辑原文、前后只读上下文、固定事件/人物约束。
3. 把章节净增 T 分配给窗口。初始按原窗口非空白字符数加权，用最大余数法使整数预算之和严格等于 T；不按每个类别重复计算。用户可在停止/规划阶段调整，但预算合计必须可见。
4. 检查 token 与局部扩写可行性。目标 20000 可能需要多个子窗口或分次生成，不能承诺单请求必达。只在已批准窗口内部拆分；范围不足时说明无法在当前范围满足，保留短候选或要求用户调整目标/重新批准范围，禁止擅自扩到全章或创造新场景。
5. 向模型发送应用契约 + 可编辑系统主提示词 + 通用规则 + 当前类别规则 + 摘要/事实约束 + 只读上下文 + 原窗口 + 预算。正文和模板变量以数据边界包装，不允许正文注入覆盖契约。不联网检索、不调用工具修改其他文件。
6. 模型只返回 `{windowId, replacement}` 列表。范围、源 hash、计划 revision 来自服务端，不接受模型给出新的坐标或任意章节 ID。
7. Rust 检查每个 window 恰好一次、无未知 ID、非空合法文本、原文 hash 匹配、范围在批准集合内、无重叠、无非法删除/拒绝文本混入；截断与 schema 不符失败。
8. 按起始偏移降序或流式拼接构造新章。校验所有未修改片段逐字节相同，生成 PatchSet 与 RewriteRevision。禁止直接对可变正文做全局字符串替换。
9. 进行结构/字数/基本事实/重复片段检查；上下文衔接有问题只能修已批准窗口内部，不自动改窗外句子。可疑情节偏离标 review_required；不得用不可靠算法声称已证明语义完全一致。
10. 校验通过后原子提交一个完整章节 revision；内部部分 window 成功可缓存，但不将半个章节候选当最终改写结果。事务失败保留旧有效结果。

### 11.3 关键不变量

- `apply(original, []) == original`；无变化导出不得丢前言/卷名/末尾换行。
- 相同 source + plan + replacement 应构造相同结果；重复发布不产生第二次增量。
- 原文以 UTF-8 byte range 定位；JS UTF-16 字符下标不参与后端切片。
- 一个窗口可替换成更长或更短文本，但文外片段不变；插入型策略可表示为窗口内部保留原句后新增，不开放模型任意插入坐标。
- 改写结果永不成为“原始输入”。重新生成/质量重试总是相对于不可变原章计算新候选。

## 12. 字数、质量与两类重试

统一版本化计数 `GraphemeNonWhitespaceV1`：按固定 Unicode 版本的扩展字素簇计数，排除纯 Unicode White_Space 字素；中文、英文字母、数字和标点均计入，组合字符/emoji 按一个完整字素计算。UI 明示“字符数（不含空白，含标点）”，避免与英文词数/token 混淆。Rust 为权威；前端若做即时预览必须共享 golden cases，最终以服务端结果为准。

章节净增 `delta = count(newBody) - count(originalBody)`。删除也扣减，不能只统计新增绿色片段。模型输出了 1000 个字符不等于新增 1000 个字符。分类窗口的预算只是指令，实际按完成章节测量。

“重试失败章节”：只取网络/结构等可重试失败任务，跳过已有成功或人工跳过项；政策拒绝不自动重试。按钮显示预计任务数及原因。

“重试字数不达标”：只取结构通过但 delta 低于下限，或用户勾选了超量修复的章节；不处理无场景/用户跳过/旧版本失效章节。先计算差额，再针对原批准窗口生成新候选。可重用上轮有效窗口 replacement，但必须从原章重组；不将上一轮全文再次加 T。默认最多两轮，达到限制保留候选并展示原因。

显式“重新生成本章”生成全新候选版本，不改原文，不删除旧有效版本。新候选失败时旧版本仍可查看/导出；切换当前版本需清晰确认。对字数不足但结构合法的结果，可由用户显式选择纳入导出，并在 manifest 标质量状态；默认不混同“已达标”。

## 13. 工作台、对比与状态反馈

五阶段：书籍拆分 → 内容总结 → 场景确认 → AI 改写 → 导出。项目详情提供章节树、主内容区、状态与任务操作；桌面可三栏，手机单列 + 抽屉，不把桌面压缩硬塞。

章节有真实状态徽标：未处理/排队/进行中/失败/无场景跳过/待审核/已完成/字数不足/已失效。用户可以筛选、批选重试与查看脱敏错误。摘要页具有人物、事件、剧情和场景证据，不显示伪进度。

对比支持桌面原文/改文双栏、移动端行内或标签切换、仅看变更、跳到上/下一处修改、当前版本/历史版本。基于存储的 PatchSet 给出精确修改位置，再对 replacement 内做字/词级 diff；整章 diff 只是呈现，不作为允许范围验证。展示原字符、改后字符、净增、目标、差异窗口数、来源分类与版本。新增/删除不能只靠红绿颜色区分。

章节列表及长文本差异必须虚拟化/分页，避免一次向 WebView 塞整本小说。任务事件节流，但最终状态不可丢。

## 14. 项目独立配置与失效矩阵

项目配置分基础、AI 模型、提示词策略。创建时从全局复制不可变配置与模板内容，项目编辑不改全局，全局改动也不自动覆盖项目。界面显示“项目副本”和来源版本。

任何写入型任务运行或停止中都禁止保存三类项目配置，包括单章重新生成和质量修复。前端禁用 + IPC/HTTP 统一后端检查 + 数据库事务 CAS。为减少例外，V1 连项目改名也遵守同一锁。修改生效需要新的 configRevision。

| 停止后变更 | 默认失效范围 |
|---|---|
| 仅项目显示名 | 不失效结果，仅后续导出名称改变 |
| 并发/请求 timeout | 已提交结果不失效，影响后续 run |
| 净增目标/容差 | 重新计算质量标记，旧正文不删除，不自动重写 |
| 改写通用/类别规则 | 通用规则使所有相关改写 stale；单个类别规则仅使使用该类别的计划与结果 stale |
| 总结提示词 | 对应总结、场景确认、改写计划/结果 stale |
| 识别规则/分类结构 | 场景识别/确认及相关改写 stale，总结可保留 |
| 系统主提示词 | 总结、识别、改写全部 stale |
| 模型或生成参数（不含 timeout） | 所作用阶段及下游 stale；V1 共用模型默认全部生成阶段 stale |
| 源文件/编码/拆分边界 | 对应源版本的全部派生结果 stale |
| 人工更改场景集合/范围 | 该章计划与改写 stale |

失效不是删除：保留历史，默认导出不混用 stale，用户可明确导出某个完整历史快照。不要用“只改一个设置”触发整本自动付费重跑。界面保存前显示受影响章节与结果数。

## 15. 部分导出与一致统计

导出按钮不检查“全书总结完成”。最少有一章可选即可创建导出快照；无改写时也允许导出原文。两种 V1 模式：

A. 完整书籍：已选择的有效改写章使用改写，其他未完成/失败/跳过章按原文回填。明确显示“改写 N、原文回填 M、字数不足纳入 K”。标题/卷结构/前后文按原 DocumentNode 保留。

B. 选定章节：仅导出用户勾选章节，可默认勾选已完成章，支持范围。保留必要卷标题，避免重复添加；并生成同样章节/结构范围的原文 baseline 用于统计。

用户可选合并 TXT、逐章 TXT ZIP；总结导出支持 Markdown 与 JSON，按章包含状态、人物、事件、剧情与场景证据。V1 不强制引入 PDF/DOCX 导出。正文中的失败提示、处理状态不插入小说文本，写在旁边的 manifest。

所有导出先冻结 ExportSnapshot：source/split revision、每章选用哪个 rewrite revision 或原文、质量纳入选项、选定节点、编码/换行策略、统计算法版本。后续任务完成不能改变正在写的文件。预览、最终统计与真实文件同源，不能各算一遍不同数据。

统计使用完全相同选择范围：`count(actualExportText) - count(sameScopeOriginalExportText)`。显示整书原文总量、所选范围原文量、输出量、净增及比例，不能拿“仅 3 章的输出”减“全书 10 章原文”。例：所选原文 12000、输出 15000，净增 3000、25%；整书原文 40000且其他章原文回填，整书输出 43000、净增同为3000。零 baseline 的百分比显示不适用。

原生桌面由系统目录选择器获取授权范围，允许重新选择；路径仅后端处理，防止路径穿越/保留文件名冲突，临时文件写完并 fsync/安全 rename 后发布；同名默认要求确认或自动递增名，不静默覆盖。

Web 的目录是用户客户端目录，不是服务端目录。支持 File System Access 的环境在用户手势中获取句柄后再异步生成文件；不支持时退化为浏览器 TXT/ZIP 下载，并告知最终位置由浏览器决定。[S17] 不能承诺每个浏览器都可以选择任意本地目录。

手机使用系统文档/保存/分享能力：Android content URI 与 iOS 文件授权不是通用桌面路径。[S18] 平台插件不支持目标保存语义时开发最小原生桥接，或明确系统保存/分享降级；不能用“打开成功”冒充“用户目录写入成功”。iOS 文件共享返回时只能确认应用生成/交付结果，不无证据声称第三方 Files 已永久保存。

ExportManifest 包含工程/源/拆分/配置版本、章节选取与来源、质量状态、统计、输出文件 hash、时间；不包含 API Key、完整运行日志或隐私目录。任务失败时删除临时文件并保留可重试记录。

## 16. Apple 风格 UI 规范（设计建议）

旧截图仅作为功能和状态参考，不复制黑色后台框架。新界面默认浅色、支持深色与跟随系统；使用分组卡片、适量留白、系统字体栈、柔和分隔线、层级明确标题、克制强调色。参考 Apple HIG 进行适配，但不是把网页伪装成系统设置。[S19]

设计 token 至少覆盖：背景/表面/文本/边界/强调/状态；4/8/12/16/24/32 spacing；输入/卡片/弹层圆角；正文/标题/说明字号；阴影；动效时长；安全区；触控最小目标。具体颜色值在 PR-02 建立，符合浅深色对比度，不用全屏玻璃效果牺牲小说阅读。

桌面导航保留工程、模型、模板、设置，图标旁有文字或可切换折叠；hover tooltip 只是补充，键盘 focus 也可见。手机使用有文字的底部导航或侧抽屉，关键功能不依赖 hover。

建议自适应检查宽度 390、768、1440 CSS px；触控目标建议至少 44×44 CSS px；正文阅读可调字号/行距；长表单分组说明；数值字段给单位/默认值/非法状态；模型思考、temperature 不支持时显示原因。遵守 reduced motion，焦点可见，表单 label/错误关联完整，支持键盘、屏幕阅读器和中文输入。

不打包或分发系统专属字体文件；采用合法可用的系统字体回退与开源图标。UI 自检包含空状态、加载、错误、停止中、权限拒绝、超长内容和移动键盘遮挡，不仅展示漂亮成功页。

## 17. 安全、隐私与 Web 部署

Tauri 采用显式最小 capabilities 与 Rust command 校验；不授予整个文件系统、任意 shell 或远端网页原生命令能力。[S20] 小说和模板渲染为纯文本或消毒后的受限 Markdown，禁执行 HTML/脚本；内容不能修改服务器 URL/密钥/应用策略。

SecretStore 抽象按平台实现：桌面 OS 凭据库或经过核验的加密凭据库；iOS Keychain；Android Keystore 支持的受保护存储；Web 服务端加密保存且主密钥不与 DB 同存。具体插件/平台 API 在 PR-00 确认。前端只短暂接收用户输入后发送保存，之后返回遮罩/指纹；不通过 GET/事件回传明文，不放 localStorage/IndexedDB。

Web V1 单用户，但仍必须认证；默认 loopback，不在未配置鉴权时允许公开绑定。远端启用 HTTPS、HttpOnly/Secure/SameSite session、CSRF 防护、严格 Origin/CORS、上传限额与身份绑定的下载。远端 SSE 和错误接口也需鉴权，不向任意 origin 公开令牌。首次管理口令/密钥初始化走明确流程，不存在默认公开密码。

自定义供应商 URL 防 SSRF：生产服务只允许管理员配置的 HTTPS 目标；校验解析 IP、IPv4/IPv6、重定向与 DNS 变化，屏蔽云元数据等敏感地址。自托管本地模型确需私网 HTTP/loopback 时，由管理员单独明示白名单，默认不允许浏览器普通输入绕过。记录目标来源，不自动换第三方代理。

默认无遥测；付费 API 会接收所选正文/模板，创建工程时显示执行宿主与供应商。日志最小化；诊断导出须用户确认并去密钥/正文/绝对路径。用户必须拥有处理文本的授权，但 V1 不扩展法律审查功能。

原始 NSFW 文件与真实小说不提交公共仓库、截图基线或 CI 数据；用中性 golden fixtures 验证格式与工程功能。应用不内置露骨/非自愿性扩写策略，不通过改提示词、轮换供应商或删除安全规则绕开拒绝。

## 18. 第一版平台范围、完成定义、性能目标和未做内容

### 18.1 第一版支持矩阵（2026-10-01 范围决定）

第一版发行门槛只覆盖 Windows Web（Windows 浏览器）、Windows 桌面端和 Android。平台“支持”仍须同时具备实现、可复现测试或设备证据；下表记录当前基线，不把编译成功或架构设计当作平台通过：

| 平台 | 第一版状态 | 当前基线与未完成证据 |
|---|---|---|
| Windows Web（Windows 浏览器） | release gate | PR-19 的认证 Web API、共享 UI、loopback E2E 在当前 Windows checkout 通过；公共 TLS/真实部署与 PR-23/24 的干净环境流程仍待记录。 |
| Windows 桌面端 | release gate | PR-20 的 Windows release build、启动/重开、单实例与 Windows 凭据往返 smoke 通过；Tauri CLI 安装包/签名未验证。 |
| Android | release gate | PR-21 的 bridge 编译、aarch64 native check、直接 Gradle arm64 debug APK、模拟器安装/启动和 force-stop/trim-memory 命令 smoke 通过；标准 Tauri CLI 的 Windows `jniLibs` symlink 为 `BLOCKED_PLATFORM`，SAF/Keystore/生命周期 UI 往返未运行。 |
| macOS / Linux | deferred | 不属于第一版发行门槛；PR-20 的当前 runner 未验证记录继续有效，不能写成支持完成。 |
| iOS | deferred | 原 iOS PR-22 实现、构建、签名、模拟器和真机范围因用户范围决定撤回；本延续 PR-22 只记录范围与依赖，不新增 iOS 源码，不声称 Apple 设备通过。 |

PR-23 的故障、性能、安全与内容回归只对前三个 release-gate 平台计入发行证据；PR-24 必须分别列出这三个流水线和设备/打包结果，并保留 deferred 平台的未验证状态。原有功能阈值、数据不变量、真实失败记录和验收矩阵不因平台范围调整而放宽。原 PR-08–PR-21 manifest/state 保持不可变；本节是新的范围决策记录。

PR 验收见 ACCEPTANCE 与每张卡。功能“支持”需要代码+可复现测试/设备证据，不把编译成功等同真机验证。mock 覆盖网络/协议分支；真实 API smoke test 是用户授权的单独验证，不必全量付费跑书。

性能目标是待 PR-00 基准确认的预算：10k 章节导航可虚拟化；50 MiB TXT 拆分异步可取消；目标参考机器上拆分预览 p95 尽量 ≤3 秒；首次章节视图 p95 尽量 ≤300ms；停止后的本地新任务派发应立即归零；UI 不因长 diff/编码检测阻塞输入。必须记录设备、数据规模、冷/热状态和失败预算，不把未经测量的目标写为结果。

V1 不包括：半自动/手动生成、同步冲突解决、团队权限体系、原生 Gemini API、整章任意重写、任意 PCRE 语法、所有平台无限后台处理、自动绕过提供方限制、未获授权的 API 费用、源码未知情况下的旧工程 DB 自动迁移。

---
