# 插图功能验收记录

更新日期：2026-10-24。本文区分源码测试、安装版操作、原图视觉、UI 截图和离线数据验证；整体验收尚未完成。以下证据路径均相对于 ignored `.codex/acceptance-image/20261024/`，不收录小说正文、提示词原文或凭据。

## 当前结论

- Windows W01–W17、Android A01–A16 共 33 例真实产物的冻结提示词任务 → 草稿 → 图片任务 → 资产链及原图 SHA-256/解码检查完成。它们是旧 `illustration-draft-v2` 基线，不能替代新模板或 GPT Image 2.5 验收。
- 旧尺寸检查为 9 例匹配、24 例偏差。按用户要求，尺寸偏差仅作 informational，不因此重生；旧报告原有 failed 字段保留。内容、风格和编辑意图的不符合项没有豁免。
- Windows e 安装回执已确认 `20261024e` 六项资源及 schema26。e 副本发现角色合并留下旧角色 occurrence 的问题；f 修复代码已在该隔离副本通过正式备份/恢复和本地同步包往返。**这不是 f 安装版通过，也不是 Windows ↔ Android 网络同步通过。**
- Windows d / schema25 的真实 EPUB、TXT 已通过内容和本地资源验证；完整双端主题/分辨率截图和新版本实际操作仍需 root 汇总补齐。
- Windows g 已实际安装，回读六项 `20261024g` 资源与 schema26，安装文件/可执行文件 hash 和时间有独立回执。Android g 目前仅构建完成、尚未安装。g 新隔离副本的正式 Storage 备份/恢复和离线包往返通过；这不是安装版备份 UI 或真实双端传输通过。
- h 源码已冻结并通过最终门禁；Android h 于22:01完成签名并交付用户自测，Windows h 于22:29安装，六项资源和 schema27 实测通过。实际受影响 Android 库仍未由代理接管验证，不能称其数据已确认恢复。

## h 交付与当前验收进度

- Android APK：36,504,510bytes，2026-10-24 22:01:10 +08:00，SHA-256 `5DA9779BEAD0249F6BF9C0A19E3FB007A212962035E009C73FEC4E08063AA358`，v2签名通过。`android-h-build-receipt.json` 是构建回执，尚无代理安装回执。
- Windows NSIS：7,950,896bytes，22:25:44构建，SHA-256 `0A47C8C62A38B63DBE81DD4F8DD8C79CD33FBE68F73FB93806F9A07C65DC1918`；安装退出0，完成时间22:29:46 +08:00。实际 EXE SHA-256 `C5861CE58EB310D8A001C4A1D94A7387FFFEA92F948C4604E4E2332F9C90875F`。构建目录 EXE 仅因 Tauri 打包后的 `UNK`/`NSS` 三字节标记不同，归一化后逐字节一致；`windows-h-executable-verification.json` 保留证据。
- `acceptance-installation-h.json`、`windows-h-installation.json`、`windows-h-runtime-observed.json`、`windows-h-schema.json` 分别保存真实安装、时间/hash来源、六项运行资源和schema27；不以构建完成时间代替安装时间。
- 源码门禁：完整Rust workspace420pass/1ignored，完整UI343pass/0skip，图片HTTP33pass，skin25pass，typecheck、contracts87definitions/34HTTP/5bridge和格式/diff检查通过。最终日志 `h-rust-workspace-tests.log`、`h-ui-tests-final2.log`、`h-server-illustration-tests.log`、`h-skin-tests.log`。原UI失败日志保留；修正的是测试在React响应viewport前抢读几何的时序，未放宽产品断言。
- 新隔离副本 `windows-schema26-to27-retry-20261024T142957Z/` 正式迁移及 `Storage::backup_to/restore_from` 已通过：25图hash/解码一致、19表备份恢复精确一致、冻结及非身份表不变、原作指纹不变。六张历史立绘标记待确认，撤销A的默认主图，B主图保留；图片未丢失。首次副本的恢复因磁盘满OS112失败，原日志保留，未计通过。schema27离线同步仍在单独验证。
- h安装版已观察第一条章节描述、每角色合并入口、严格高频候选、二次确认和恢复提示。截图完成后仍需逐图视觉审查；只采集不计通过。完整矩阵、实际手动合并、删除/导出、LAN和Android验证尚未完成。

## 原图与安装版证据

| 项目 | 已有结果 | 证据 / 限制 |
|---|---|---|
| 33 例真实生成追溯 | 33/33 链路、原图 hash 与解码核对完成 | `artifact-validation/native-ledgers-baseline-20261024T032615Z.json`；Android preflight 不计正式样本 |
| Windows 旧原图审查 | W09 服装、W17 编辑意图不符合；W02/W06 CG 风格待复核 | `windows/original-image-review-v2.json`、`windows/original-image-review-root-supplement.json`；生成成功不等于视觉通过 |
| Android 旧原图审查 | 12 pass、3 needs_review、1 fail；16 张 hash 匹配 | `android-original-review-readonly-summary.json`；A02/A06/A10 CG 待复核，A16 编辑动作不符合；11 项尺寸偏差仅 informational |
| 新 2.5 Windows 原图 | D01–D04 已保存并独立查看，仍有待复核项 | `windows/original-image-review-d01-d02-independent.json`、`original-image-review-d03-independent.json`、`original-image-review-d04-independent.json`；CG 表现、年龄或动作细节未全部通过 |
| D05 最小编辑意图 | 独立原图审查 pass：只修改光线，角色、衣服、位置、动作、场景与参考风格保持；冻结链路/hash 通过 | `windows/original-image-review-d05-independent.json`；来源为 f 安装版、v5、GPT Image 2.5 图生图，不能反向豁免 D01 的 CG 风格待复核；单张 1280×800 项目页任务入口审查通过，不代表 UI 矩阵 |
| d 原生导出 | EPUB 封面 + 1 张正文图，顺序、bytes/hash、资源本地化通过；TXT 与两份冻结正文逐字节一致 | `windows-d-export-validation-20261024T075447Z/summary.json`；经实际 Windows UI/保存对话框导出，明确仅 d/schema25 |
| e 安装确认 | 六项资源为 `20261024e`，观察到 schema26 | `acceptance-runtime-e.json`；不代表全部页面截图或 f 修复已安装 |
| g 安装确认 | Windows 六项资源为 `20261024g`、schema26；实际安装时间及 EXE hash 已核对 | `acceptance-runtime-g.json`、`windows-g-install-result.json`；Android g 仅构建，完整双端 UI/网络同步尚未通过 |

## schema26 补偿与离线数据验证

原始只读一致副本为 `windows-schema26-copy-20261024T081441Z/`。第一次本地同步包导出因旧角色 occurrence 指向已删除角色而失败；原失败报告保留。迁移当时关闭外键，依赖级联删除没有清理该行。修复改为显式删除旧 ID 的 occurrence，并在正常 `Storage::open` 中幂等修复“旧角色已不存在、同项目 redirect 存在且 canonical 角色有效”的孤儿；不修复其他未知孤儿或跨项目错误。

修复在另一隔离副本 `windows-schema26-repair-copy-20261024T083130Z/` 执行。最终报告为该目录的 `schema26-final-verification-summary.json`，状态 `passed_for_captured_state`，明确记录 `fixedNativePackageVerified: false`、`nativeTransferVerified: false`、`productionWrites: false`。

| 核验 | 结果与边界 |
|---|---|
| 正常打开补偿 | 只有 `illustration_character_occurrences` 改变，22 → 21；重复章节归并，其他资产、任务和原始 bytes 不变。`compensation-proof.json` 保存前后证据。 |
| 正式备份/恢复 | 调用生产 `Storage::backup_to/restore_from`；16 张插图相关表原始内容完全一致，24 张真实资产的解码、MIME、尺寸、SHA-256 一致。 |
| 正式离线同步包 | 使用生产导出/应用 API，package v3 / schema26；本地隔离数据库往返通过，24 张真实图 bytes 一致。没有网络传输或设备同步操作。 |
| 同步 JSON 比较 | 8 张表中的 JSON 字符串因对象键序重序列化，原始字符串 hash 比较失败并保留。按稳定主键、非 JSON 列、解析后的全部 JSON 值与已存 ordinal 复核一致；`schema26-readonly-checks/offline-sync-json-normalization-v2.json` 通过。未豁免任何字段值差异。 |
| schema25 → 26 保留 | 旧副本 21 张资产全部保留，当前 24 张；47 条冻结草稿/任务记录及 2 条主立绘不变；1 条真实角色 redirect 有效。 |
| 多立绘角色合并边界 | 该真实副本中被合并的旧角色没有立绘，故 `retargetedPriorAssetCount=0`。多张旧立绘迁移、双主图冲突、旧任务晚完成由隔离测试覆盖，尚不能宣称该场景已在安装版实测。 |
| 原作品保护 | 原项目指纹仍为 `e3636439af35aa0df5d31beef272cc13aceb38ceb2f5e3cf634f84ab9a7db501`；没有对原作品刷新角色或写入。原库既有缺失 blob 不属于本轮修复，QA 图片均完整。 |

runner 的二进制、源码 hash 和构建版本保存在 `artifact-validation/schema26-runner-build-repair-20261024T082806Z/build-provenance.json`。该冻结 runner 包含 occurrence 修复，早于随后收窄的 v5 模板依赖收集代码及上下文预算补丁；离线结果不能替代后两项的最终测试/安装验证。模板依赖修复仅从草稿/提示词任务的 `context.promptTemplate.id` 收集独立绘图模板，忽略用户材料中形似 JSON 的 ID。

## g 安装数据的隔离复验

只读一致副本 `windows-schema26-g-copy-20261024T104159Z/` 关联 g 安装回执，原库仅以 SQLite `mode=ro/query_only` 打开；所有 Storage 写入、备份、恢复和本地同步均在该独立目录。`g-final-verification-summary.json` 为 `passed_for_captured_state`。

| 核验 | g 副本结果 |
|---|---|
| 正式备份/恢复 | `Storage::backup_to/restore_from` 完成；16 张插图相关表原始字段及 JSON 完全一致，25 张真实生成资产的 bytes、SHA-256、MIME、解码尺寸一致。 |
| 正式离线同步包 | production package v3/schema26 导出并应用到独立空库；25 图及全部 16 表解析后的字段值、主键、ordinal 一致。8 表只有 JSON 键序不同；`offline-sync-exact-comparison.json` 的失败保留，`offline-sync-json-normalization-g.json` 逐字段核验通过，不豁免内容差异。 |
| 当前引用 | 1 条角色 redirect、2 个主立绘、1 个封面、1 处正文 placement、1 个场景草稿和 2 个场景角色关系完整保留。 |
| v5 提示词追溯 | 1 个真实 v5 草稿及 1 个对应提示词任务的完整上下文、预算、覆盖范围、模型/模板快照与 hash 在三份数据库中一致；`g-context-binding-preservation.json` 通过。不是额外模型调用或画质验证。 |
| 原作品与既存缺失 | 原作品指纹保持不变。原库 295 条既存缺 blob 的 hash 集合与 e 副本完全相同，本次 QA 图片与来源检查无缺失；未对这些无关旧记录作修复。 |

独立 runner 来源为 `artifact-validation/schema26-runner-build-g-cache-20261024T104159Z/build-provenance.json`，保存源码、依赖锁、编译工具和二进制 hash；构建前后源码稳定。首次使用项目离线缓存因缺 `bitflags 2.13.2` 失败，记录保留；随后使用已有用户缓存成功，无生产依赖改动。复验只证明“已安装 g 时捕获的数据 + g 源码 Storage API”的隔离往返；`nativeTransferVerified=false`、`productionWrites=false`，没有操作设备或模型。

## 源码测试与最新行为

- e 源码全 Rust workspace 测试曾通过，只有 1 项原本忽略的集成测试；e UI 292/292、skin 25/25、typecheck 与契约检查通过。来源为 `e-rust-tests.log`、`e-ui-tests-final.log`、`e-skin-tests.log`；这些结果不包含之后全部 f 改动。
- f 源码门禁已通过：server prompt 14/14、HTTP 18/18、application illustrations 27/27、storage lib 85/85，`cargo fmt --all --check` 通过。application 包含 1000 → 3000 章实际角色合并、冻结预算重建及旧 v4/v5 草稿兼容，最终套件耗时 114.16 秒。证据：`prompt-budget-http-f.log`、`prompt-budget-application-f.log`、`storage-full-f.log`；prompt/fmt 结果由执行代理确认。
- f 前端门禁已通过：UI 314/314、零 skip，skin 25/25，typecheck 与契约 85 definitions / 33 HTTP operations / 5 bridge commands。证据：`f-ui-tests-final.log`、`f-skin-tests.log`及主代理门禁结果。主代理随后报告 Windows f 构建完成；源码门禁不替代安装回执或实际验收，下面的 g 修复不在已冻结 f 产物中。
- storage 全量门禁包含 occurrence 补偿、迁移后不先 refresh 的立即 FK/同步验证、幂等 reopen、未知/跨项目孤儿保留，以及最终 v5 模板依赖收集/往返。测试数据均隔离，不能替代新安装包验证。
- schema26 曾以同名/别名合并为目标，但本次审查证实无标注括号提名、逗号后丢失主语及存储 aliases 二次解析会扩大错误关系；以下 schema27 修复取代该规则。角色频率仍每章去重、每页 5 位。
- 文本/图像模型共用完整编辑器；获取列表不替换选择。图生图 ID 默认跟随文生图的同一个原始 ID，手动覆盖保留，不猜后缀。
- 两端默认 1024×1536；v4/v5 包含所选尺寸/比例。专用提示词默认模型独立于总结模型；v5 可冻结独立模板的系统前后片段，旧 v4 可继续使用。图生图保持原图风格和用户明确的最小编辑范围。
- 场景只使用自身定位范围内的已知姓名/别名候选，确认参与者后逐一绑定参考立绘；主立绘显式选择或解除。资产删除在同一事务中解除当前项目正文插图、封面和主图引用；活动/unknown 任务引用仍先阻止，历史导出和冻结证据保留。单独“移除插图”只删除 placement。
- 千章/合并角色上下文按实际系统模板和 JSON 转义开销分配预算，不删除完整存储资料。独立审阅发现的旧角色 ID 与模型参与者列表不一致、场景抽取未标记 compacted 两处已修正。真实本地 fake-provider HTTP 回归验证最终请求 ≤16000 字符、canonical 绑定一致且原任务输入不改写；这不是新的真实上游模型验收。

## g 图片入库与 GC 并发修复

f 冻结后的只读审查发现：同一图像重新导入或任务完成时，旧代码在写事务前发布/复用文件；旧资产删除后的 GC 可在其数据库引用建立前移除同 hash 文件。这是并发交错缺陷，不是已观察到的生产图片丢失。

g 源码将普通入库、任务完成和项目同步导入的文件发布、blob 登记、资产/任务引用写入置于同一个 SQLite Immediate 事务；同步导入先在锁外解码和验证，同步导出的缺失文件恢复也持写事务。GC 的引用检查、行删除与物理文件删除持同类事务。数据库 DELETE 失败时保留文件，物理删除失败时回滚登记删除。已完成任务重放、失败/取消任务和已删除结果不再先发布无用图片。无 schema 版本变更。

同轮审查发现备份在数据库快照完成到 blob 复制之间也只有进程内锁，另一 Storage 可在此时 GC。`backup_to` 现在用同库独立 guard 连接取得 Immediate，持续到数据库备份和文件复制完成；源连接自身不持写事务。实际 SQLite API 探针确认源连接自持写事务会返回 Busy，而独立 guard 下可完成，未提交行不进入备份。复制失败会释放 guard，保留源资产。恢复仍是离线/新目标整库恢复，没有新增在线恢复能力。

最初 5 项可控测试、storage 90/90、runtime-core illustrations 27/27（86.08 秒）及 storage 格式检查通过后，独立审阅补发现同步入口和备份窗口，因此该轮门禁不是最终 g 冻结结果。扩展后的 12 项测试覆盖双连接发布/GC 两方向、同步导入/导出恢复、备份后删除再恢复、复制失败释放锁、数据库 FK 拒绝删除、重复结果/已删资产、失败入库及同 hash 去重。最终 storage lib 97/97（15.72 秒）、runtime-core illustrations 27/27（84.71 秒）、pr23 fault matrix 3/3、pr24 release flow 1/1、storage 格式和 diff 检查均通过；源码已冻结。最终日志为 `storage-full-g-sync-backup.log`、`image-gc-application-g-sync-backup.log`、`storage-release-regression-g-sync-backup.log`，先前结果保留。一次误用旧 application 包名的命令在执行测试前失败，旧日志保留，应用最终结果使用 `runtime-core` 包。独立代码复核未发现新增 P1/P2；断电及 commit I/O 故障未注入，不能宣称其故障覆盖。随后由 root 完成 Windows g 安装，安装证据与源码测试分开记录。

## h / schema27 角色误合并修复

用户截图报告不同人物混入同一角色的 aliases。代码确认无标注括号提名被全项目姓名表提升为别名、描述按逗号截断丢失主语/否定、存储 aliases 二次解析和无条件传递合并三类风险。当前 Windows 库未包含截图中的角色库；未取得用户自测 Android 的实际触发数据，因此这里是根因代码证据与隔离回归，不能冒称生产数据已验证恢复。

schema27 仅接受严格同名和完整明确的别名声明；关系描述、引号后另有谓词、否定及共享别名歧义不合并。无标签“甲（乙）”本身不足以证明同一人。首次显示描述取按章节顺序第一条非空有效观察，已手工编辑的描述保留；原总结和角色证据不删减，提示词仍可选择带括号描述的原始资料。

升级先归档旧角色/redirect/频率/主图记录，再依据 redirect 源名称快照和有效总结恢复角色。旧 aliases 不用于凭空创建人物。资产只有在原 job/draft 目标及身份可确认时才自动回归，原图 bytes、任务、草稿和冻结参考输入不改。旧逻辑可能保留甲的 ID 却把显示名改成乙，且既可能有 redirect，也可能根本没有 redirect；这两类都不能仅凭 targetId 猜回原人。无确定来源的图留在当前库并标记 uncertain；存在身份覆盖风险的主图清成显式 null，旧运行任务晚到也保留此不确定性。新 asset origin 冻结原角色 ID 和名称。Windows h 已接收到不含正文的恢复回执并显示相关提示；这不是实际受影响 Android 数据验证。

手动合并要求同项目、双方当前 revision、目标出现章节数严格更高；同频、自身、跨项目、过期请求原子拒绝。明确的 manual 边跨刷新/重启/备份/同步保存，目标名称和主图保持，不能因源角色的歧义别名顺带吞入第三人。旧 PATCH `mergeCharacterIds` 非空被拒绝，统一走新合并端点。原场景别名可经 redirect 使用 target 资产库与主立绘，人数缩减需重新确认。

源码门禁：domain 解析 3/3；application illustrations 29/29（72.64 秒，包含千章夹具、原名无图合并后使用 target 主图、括号原资料仍参与提示词）；加入有/无 redirect 两种 keeper 身份覆盖保护后的最终 storage 全量 105/105（15.60 秒）。核心手动场景路径末次定向 1/1 通过。日志为 `application-identity-schema27.log`、`application-identity-schema27-manual-final.log`、`storage-identity-schema27-final2.log`，此前失败及中间结果保留。所有测试使用隔离数据，未写生产库、未调用模型或操作设备。领域/存储源码冻结，最终 HTTP/界面门禁由 root 汇总。

暂停前的 g overview/cover 独立实际视觉记录为 `windows/ui-g-overview-cover-independent-review/review.json`：183 条已审（171 pass、12 needs_review）、468 pending；67/179 联系表实际打开，完全相同 SHA 可复用同一次审查。小窗口项目详情裁切与旧封面 contain 留边需 h 复测；这不是新 h 页面通过。其他代理后续结果应独立记录并保留这份 partial。

## 待完成

1. Windows h 已安装，Android h 已交付自测；完成双端实际升级/操作验收，不以源码门禁或隔离 runner 代替安装版行为。
2. 完成新 2.5 的额外 9 例 D01–D05 / E01–E04 的剩余项及逐图结论；D05 最小光线编辑已独立通过，D01–D04 不能视为全部视觉通过。
3. 所有增改页面在 Windows/Android 的分辨率 × 日间/夜间/自定义主题下实际截图、识别并修复。助手清单只是计划；WebView CSS viewport emulation 需标明实际 CSS、DPR、安全区与截图像素，不能冒充物理窗口/系统弹窗验收。
4. 通过正式同步 UI 完成双端传输，保留 transfer 回执，核对资产 bytes、主图、redirect、冻结引用/草稿、插入位置和离线展示。上述本地同步包往返不计 native LAN 通过。
5. 补最新安装版的别名角色多立绘合并、活动任务保护、级联删除/仅移除正文图等真实操作证据，并由 root 汇总完整验收结果。历史失败、未捕获状态和待复核项均保留。
