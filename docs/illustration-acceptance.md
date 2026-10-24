# 插图功能验收记录

更新日期：2026-10-25。本文区分源码测试、安装版操作、原图视觉、UI 截图和离线数据验证。最新 l 修复的证据位于 ignored `.codex/acceptance-image/20261025/`；后文 h 及更早记录仍相对于 `20261024/`。不收录小说正文、提示词原文或凭据。历史完整方案尚有独立待验项，不能用本轮局部通过代替。

## l：安全区坐标修复与最终产物

k 的安卓原生6张键盘截图暴露了额外24px偏移：iframe采用 `border-box`，矩形从y=0开始，但内容在 `padding-top:24px` 后；仅计入边框仍会让弹层底部越过键盘16px。l把iframe内容起点转换提取为共用函数，视口裁切和背景重绘同时计入边框、内边距及缩放，没有修改全局皮肤或安全区样式。k失败截图及独立结论完整保留，不判最终通过。

| 最终安装包 | 核验 |
|---|---|
| Android arm64，05:49完成，36,678,962 bytes | `android-l-build-receipt.json`、`android-l-installation.json`；SHA-256 `7B54D165AFE33940F2B388558469ECEF1DEB43ED262D3814E76F8474A46CFE96`；原输出 `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk` |
| Windows NSIS，随后构建，05:55安装 | `windows-l-installation.json`；SHA-256 `D29C3FE45D52BAE2C43E20E0E7333E2C7F91D8E3FB8FA69BAFACE3304696AC40`；实际EXE `191DB70A1DA00E40E225BC307C3FBD4E14897A8C767036EFAFE5095F5E375121`；原输出 `target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe` |

最终l完整UI **363/363**通过（`l-ui-tests-final.log`），共享picker **21/21**及皮肤源码 **9/9**、typecheck通过；Rust、契约与删除逻辑未在本次几何修正中改动。回归实际复现 `rect top0 / paddingTop24 / child716或366`，并包含多层iframe、非等比缩放、壁纸像素对照。新的原生采集助手按内容起点把祖先可视区域换算到物理坐标，并要求弹层完整在范围内；用k六张失败数据作为负对照，六张全部被正确拒绝（`android/l-helper-k-negative-control.json`）。仍须逐张查看ADB原图，几何断言不能代替视觉结论。

Windows l安装后实际测试三种下拉列表，完整获取96个文本候选及64个图像候选，搜索选择ID成功，关闭编辑器而未保存测试变更。960×640自定义皮肤的3张最终原图已逐张独立审查通过，回执在 `windows/l-{text,t2i,i2i}-dropdown/independent-review.json`；k的18张桌面矩阵保留为先前版本证据。

Android l采用保留数据的覆盖安装，实际 APK hash 与产物相同。最终原生ADB截图 **8/8** 经逐图独立审查通过：文本下拉在320×740、844×390的日间/夜间/自定义主题共6张，文生图下拉在这两个尺寸的自定义主题共2张。每张记录真实物理尺寸、DPR1、24px安全区和软键盘；完整弹层底边均在键盘上方8px。自定义背景位置/尺度连续，磨砂保留，底层表单文字没有透叠。回执在 `android/l-text-dropdown-physical/independent-review.json` 与 `android/l-t2i-dropdown-physical-v2/independent-review.json`。文本、文生图的实际搜索/选择回执另存 `l-text-selection.json`、`l-t2i-selection.json`，测试编辑未保存。原生尺寸、density及皮肤恢复到采集前状态。

首轮文生图采集在ADB预检时超时，零张图片且未改变设备设置；失败回执保留，不计通过。用户随后明确确认安卓手测无问题并要求提交推送，本轮结束截图扩展。最终l安卓图生图专门截图未采集，不能计入已通过矩阵；其共享逻辑由源码和最终Windows实际选择验证覆盖，用户手测结论单独记录，不替代缺少的代理截图。

两端j→k→l升级/重启的完整项目快照及最终GET审查 **125项通过、0失败、0待验**（`j-k-l-fixture-upgrade-persistence-20261025-02.json`）：夹具记录保持0，4图、1处正文插图、封面、主立绘和手动角色映射保留；其他Windows30条、Android16条记录的捕获字段不变。具体清理、角色合并和素材GET验证见j/k记录；最终l内容完整性收据另存两端 `l-integrity-after.json`，4图实际GET的SHA-256、字节数及解码尺寸不变，公开提示词草稿和任务列表均为空。本轮没有新增实际模型生图请求。

## k：中间安装包与软键盘复测（已由l替代）

k 沿用 j 的 schema28 与历史删除语义。安卓安装版复测发现父窗口的 `visualViewport` 会随软键盘缩小，嵌入工作台的视口却不变；共享模型选择器改为取所有同源祖先可视区域的交集。短横屏弹层保留搜索、关闭和可滚动候选，隐藏重复说明；完整壁纸的位置、尺度及其他界面皮肤不变。

| k阶段产物（已由l替代） | 安装与来源核对 |
|---|---|
| Android arm64：`apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`，04:33完成，36,678,910 bytes | SHA-256 `3436793BD4A33FCC8913E436FBBA2DE99CE68449144E19097FB6D80F9BF50FA7`；v2签名通过，`android-k-build-receipt.json`、`android-k-installation.json`确认模拟器覆盖安装且实际 APK hash 一致 |
| Windows：`target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe`，随后构建，04:42安装 | SHA-256 `ECE914A985B79F7C8419F9BBEBFE150650B37E117C2E6E6079C1C424C6D96E14`；实际 EXE `112FFE28131917163C220942EE2245D51F106173E887726A79800458E3A9E4D2`；`windows-k-installation.json`、`windows/k-runtime.json` |

按安卓先构建、Windows后构建，Windows先验、Android后验执行。最终源码完整 UI **363/363** 通过（`k-ui-tests-final.log`），typecheck、契约92定义/35HTTP/5bridge、Rust格式及diff检查通过。Rust未在j之后改动，沿用434通过/1项既有忽略的完整门禁。祖先缩放/边框/多层视口以及190px可用横屏的实际浏览器回归包含在21项模型编辑器测试中。

Windows k 三类下拉框在960×640、1440×900和三主题下共18张逐图独立审查通过，输入框、右侧箭头、长ID和搜索/候选可见，自定义背景连续；回执在 `windows/k-{text,t2i,i2i}-dropdown/independent-review.json`。实际获取96个文本候选及64个图像候选，分别搜索并选择文本、2.5文生图、2.5图生图ID后关闭编辑器，未保存修改。重启后的夹具记录仍为0，4图实读字节及hash不变（`windows/k-after-restart.json`、`windows/k-integrity-after.json`）。

Android j 的正式原生界面操作完整通过，接着覆盖升级至 k 并启动核验持久化：16条夹具记录依次降为15、13、11、4、4、0、0，全局和项目相同；其他16条记录的捕获字段不变。共享草稿最后引用被删除后清空；13份草稿和13项提示词任务的公开列表均降为0；4图经安装版 content GET 检查SHA、字节数、解码尺寸不变，封面、主图、正文引用保留。旧场景别名能使用合并后的主立绘及另一个版本。`android/j-to-k-fixture-machine-verification-final-20261025-01.json` **192项通过、0失败**，其中升级前后完整持久快照只在时间和运行版本上不同。其3个可选证据缺项单列，不能视为完整旧方案验收；最终k模型选择证据另行记录。

安卓截图使用真实模拟器 `wm size` 和 ADB PNG。j的图像下拉软键盘遮挡截图作为失败证据保留；k首次采集未打开列表、第二次采集在3个稳定样本前超时，均未计通过。后续重采不覆盖这些回执。

## j：下拉列表背景与生成记录联动删除

用户要求自定义皮肤继续显示同一张完整背景，仅模型下拉弹层遮挡底层表单文字。文本、文生图、图生图共用选择器，在原壁纸的相同视口位置、尺度下绘制局部隔离层并保留磨砂。没有调整其他面板、系统状态栏或全局皮肤透明度。j 还修复了输入框滚出屏幕或窗口缩小时弹层越界的问题。

全局图片通知的单条、跨页多选、全部、失败事件清理及项目内“核查后放弃追踪”统一写入 schema28 删除标记。公开任务、生成记录、已载入的无引用草稿同步移除；另一个可见任务仍在复用的同一草稿保留，最后一个引用删除后再移除。内部冻结请求保留用于幂等和图片来源，不再提供重放或载入入口。清理不删除已生成图片、主立绘、封面及正文插图，活动任务和确认后变化的事件受版本检查保护。

| j阶段安装产物（已由k替代） | 回执 |
|---|---|
| Android arm64 release，先构建，01:52完成；02:33对模拟器保留数据升级 | `android-j-build-receipt.json`、`android-j-installation.json`；SHA-256 `8CEA20144A4F1FA581F3BF747A834F710ABD86E970204662B0F160B41D2B1A70`，已安装 APK 与产物相同 |
| Windows NSIS，随后构建并于01:57安装 | `windows-j-installation.json`、`windows-j-runtime.json`；NSIS SHA-256 `684754CF7D762D8C680F21C9D8624EC2F7E138D3B1ED0DCDC03A23A5FF2F43D2`，实际 EXE SHA-256 `13D7586F766D457E4C9DC69E3E77F097DBEA48CD65CF242D294E890D7A54BA2D`，六项资源为 `20261025j` |

Windows 安装版先测，Android 后测。模拟器由 c 升级到 j，原28个项目、16个任务保留；不是用户实体手机的资料恢复验收。独立夹具通过正式原生同步协议传入安装版，项目范围和执行计划 hash 均复核。Android 使用 ADB TCP 桥连接原生同步端口，传输回执成功；不能表述为实体设备 Wi-Fi/LAN 验收。没有直接 SQL 写入生产库，没有新增模型生图请求。

Windows 实际操作记录：16项夹具任务经单条删除、共享草稿的两次删除、未知任务放弃、跨页多选、失败清理、成功通知清理降至0；全局与项目结果一致，重启后不恢复。4张资产、1处正文图、封面和主立绘保持；另外30条历史任务的已捕获字段不变。`windows/j-fixture-machine-verification-20261025-02.json` 的174项捕获字段检查通过。没有对另外30项执行全局“清空全部”；该入口的完整删除、活动保护及跨页范围由 UI/HTTP 回归覆盖。

安装版另验证低频、无图的“小陈”手动并入高频“陈远”：旧场景角色重定向到合并后的两张立绘，默认选择主图，可切换另一版本。历史静态回执保留原请求。`windows/j-protected-data-and-content-integrity-20261025-01.json` 比较生产库只读事务、升级前副本及旧基线：原作品964章的23张相关表和正文 blob 一致，指纹仍为 `e3636439af35aa0df5d31beef272cc13aceb38ceb2f5e3cf634f84ab9a7db501`。Windows 清理后4图通过安装版 content GET、SHA、字节数和解码验证，公开草稿/提示词任务列表均为空。

本轮源码门禁：Rust workspace434通过、1项既有忽略；图片 HTTP21通过、storage116通过、sync11通过、skin25通过；typecheck、契约92定义/35HTTP/5bridge、Rust格式及 diff 检查通过。最终完整 UI360/360通过，日志 `j-ui-tests-final2.log`。首次 j UI 门禁358/359通过的失败保留：GPU 圆角边框两个像素出现1级蓝色抗锯齿变化。只修正测试的边缘容差，内部/文字仍逐像素相等；移除背景隔离层的负对照仍有100056个不可容许像素并正确失败。未改产品或重用旧包冒充新构建。

Windows 三类下拉列表共36张（四尺寸×三主题）已逐张独立审查；自定义壁纸连续、文字不透、弹层边界正常。960宽文本组的输入框在视口外，只判可见弹层，不宣称整张表单覆盖。Android CDP模拟截图出现重复合成/裁切及尺寸失真，原失败图和回执保留，全部排除正式矩阵；改用实际 `wm size`、density160 和 ADB原生PNG，每格记录真实CSS、DPR、安全区、物理尺寸与哈希。后续原生矩阵和安卓功能结果独立记录，不以采集完成自动判为视觉通过。

## 原始方案历史验收（独立待验项仍保留）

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
- 新隔离副本 `windows-schema26-to27-retry-20261024T142957Z/` 正式迁移、`Storage::backup_to/restore_from` 和离线项目包 export/apply 已通过：三份库的25图hash/解码一致、19表备份恢复精确一致、离线同步19表字段值一致，冻结及非身份表不变、原作指纹不变。六张历史立绘标记待确认，撤销A的默认主图，B主图保留；图片未丢失。首次副本的恢复因磁盘满OS112失败，原日志保留，未计通过。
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

schema27 实际副本往返主报告为 `windows-schema26-to27-retry-20261024T142957Z/schema27-offline-roundtrip-checks/summary.json`。正式项目包 v3/schema27 为69,300,606bytes，SHA-256 `d5dc612979c739052533b832cb32527701d2882651116cbed97da121ef1d2bdd`；保留1条redirect、9条asset origin及1条recovery记录。manual表为空且空表完整传输，真实非空手动边本次未覆盖，仍仅计源码测试。离线接收库9表只有JSON键序差异，原始比较失败报告保留；逐主键、全部非JSON字段和解析JSON值的19表比较通过。没有安装版同步UI或双端网络操作。

六张待确认图是W05/W06/W07/W08/W15/D02：全部冻结job/draft目标仍为A原ID，图片没有搬移。旧aliases存的是连写称谓说明，未形成新规则可确认的独立同人关系；A没有入向redirect，属于旧keeper可能无redirect改名的保守检查。v2/v4资料为自由文本，没有结构化身份快照，因此未从提示词猜归属，也未判定图片已画错。此前通过UI选定的W07主图清空后需人工确认。身份摘要见同副本 `schema27-readonly-checks/qa-uncertain-identity-evidence-v2.json`。原作指纹不变，295条既存缺blob及90项既存FK问题没有新增；不代表用户Android问题库已验收。

该轮runner二进制/源码来源保存在 `artifact-validation/schema27-runner-build-retry-20261024T144720Z/build-provenance.json`，二进制SHA-256 `1c5715530fa0393760b0468e03a43300df81f13cce3855cbc79674da3af47a51`。初次独立助手宏语法编译失败日志保留，修正只涉及ignored助手，未修改产品源码；最终正式API执行288.8秒，未调用模型或操作设备。

暂停前的 g overview/cover 独立实际视觉记录为 `windows/ui-g-overview-cover-independent-review/review.json`：183 条已审（171 pass、12 needs_review）、468 pending；67/179 联系表实际打开，完全相同 SHA 可复用同一次审查。小窗口项目详情裁切与旧封面 contain 留边需 h 复测；这不是新 h 页面通过。其他代理后续结果应独立记录并保留这份 partial。

## 待完成

1. Windows h 已安装，Android h 已交付自测；完成双端实际升级/操作验收，不以源码门禁或隔离 runner 代替安装版行为。
2. 完成新 2.5 的额外 9 例 D01–D05 / E01–E04 的剩余项及逐图结论；D05 最小光线编辑已独立通过，D01–D04 不能视为全部视觉通过。
3. 所有增改页面在 Windows/Android 的分辨率 × 日间/夜间/自定义主题下实际截图、识别并修复。助手清单只是计划；WebView CSS viewport emulation 需标明实际 CSS、DPR、安全区与截图像素，不能冒充物理窗口/系统弹窗验收。
4. 通过正式同步 UI 完成双端传输，保留 transfer 回执，核对资产 bytes、主图、redirect、冻结引用/草稿、插入位置和离线展示。上述本地同步包往返不计 native LAN 通过。
5. 补最新安装版的别名角色多立绘合并、活动任务保护、级联删除/仅移除正文图等真实操作证据，并由 root 汇总完整验收结果。历史失败、未捕获状态和待复核项均保留。
