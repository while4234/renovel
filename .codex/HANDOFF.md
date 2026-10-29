# Project Handoff

Last updated: 2026-10-29 Asia/Shanghai
Root: D:/workspace/reNovel · main · delivered 1.0.1

## Goal / Current Position
联合完成 AI2API + RENovel 生图稳定性与任务恢复 1.0.1。功能、部署、双端构建、安装验收、本地 check:ci、release:check、精确实现提交 CI 和 GitHub/Gitee 双源发布均完成。没有子代理或跨窗口消息。

## Implementation
- 图像专用结构化错误、短任务查询、同 key/同实例/同凭据且保留期内有界恢复；已有 job ID 只查询原任务，错误时不降级同步收费路径。
- 原图先 fsync/原子留存再幂等绑定资产；批次补齐原资产放置。未知、明确失败/拒绝均不自动新建生图；用户再次生成有费用提示。
- 统一单张/批次/通知/模型测试错误详情、恢复入口、脱敏复制和过程记录。模型主机可见，旧 GPT/Codex/文本兼容。
- 主要文件 crates/providers/src/{image_errors.rs,images.rs,images/jobs.rs}、storage/src/illustrations/image_recovery.rs、server/src/illustrations/image_recovery.rs、ui/src/illustrations/image-recovery.tsx。协议/分类 docs/image-jobs-protocol.md、docs/image-recovery.md。
- AI2API 运行源码 2404b2f 已部署，功能1.0.1/协议1，任务卷持久化；14:48:59计划任务重启结果0，公开健康/目录/能力/结果通过。其本机/容器网关各353测试、根54测试通过，无remote。

## Validation / Evidence
- 批次 .codex/acceptance-image/20261029-v1.0.1-image-recovery。
- check:ci通过：UI338 passed/130 optional browser skipped；skin26；Rust542 passed/1 existing ignored/0failed。另29个真实浏览器回归全部通过、0skips；契约检查补齐模块路径识别并纠正recover handler登记。
- Windows原生故障：创建502但网关已留存、正常关闭重开、首次结果截断，最终同job同asset；create1/generation1/download2。8种错误检查通过。最终安装后原结果仍在；原有项目与模型保留。
- 唯一真实公网验收：公开灯塔场景，Seedream5 Pro双参考图2K，逻辑操作376a99c0-544e-4d2b-9cb2-1059455fbc73，网关e436125067e947dcb746d9d21f0831f4。Windows生成中关闭重开成功恢复，1次创建/1次生成/0次签名/2次参考缓存。对应账号时间窗唯一26积分扣费（按时间关联，不含task ID）。禁止再运行付费生成脚本。
- JPEG2496x1664/663916bytes，SHA256496d2e904e71945904b140bc444b7cdf35efc7b1564647a9a1f18654e324276a。Windows保存并重复恢复仍同asset；网关重启前后共4次公网下载哈希相同。
- Windows四主题完整CSS矩阵40截图；原生无覆盖960x640/1024x768/1280x800/1440x900另有截图；768x1024受OS最小宽度限制为944x1024，精确768用已安装WebView补充。
- Android安装最终emulator-ui包，五尺寸四主题40原生截图、320x280输入可达，恢复390x844。模拟器系统ANR冷重启后恢复，无清数据；遮挡截图已重采。手机功能/后台/切网/升级/语音由用户实测，不能声称实机通过。

## Artifacts
- 正式NSIS SHA256 dbb2c3420b7c9011852423a2ee775bee472eec6b404ae934977bd4ff1f750dc8。
- 正式arm64 APK SHA256 2decc96fe471fd92842f674285d2e7f104c4c66474e8e001d181b0034ded7b67；versionName1.0.1/versionCode1000001；同包名与签名，轻量不带模型权重，语音库保留。
- 本地UI-only APK SHA2562364e564884a2ae748a9a4a650048fff9c4e6a786dfc63f83874ace791faa2b2，绝不发布。
- SourceDigest29a0d2f4cec64031de93c6c9261867708a2233b3ce2a19317ace75204bd17a4b；正式包在 artifacts/private/updates/1.0.1 与验收批次。验收receipt已生成。
- 清理保留20261029-v1.0.1-image-recovery、20261029-v1-release、20261028-management-spacing；删除旧background-creation批次7个包/176365907bytes；交付前再次预览0候选，当前空闲28969779200bytes。小截图/日志保留。

## Delivery / Remaining
- 实现1347b4dbfad292f283eac4a2bd00835a206888a2已推送origin/main；精确提交CI成功：https://github.com/while4234/renovel/actions/runs/40834374991。
- 正式版：https://github.com/while4234/renovel-releases/releases/tag/v1.0.1 和 https://gitee.com/RondleLiu/renovel-releases/releases/tag/v1.0.1（Gitee release1252692）。两站各8附件匿名SHA256通过；GitHub两个latest清单及Gitee稳定发现均解析1.0.1。
- 已安装Windows的gitee/github/auto更新检查均up_to_date，原source偏好已恢复。publication.json、installed-stable-discovery.json、delivery-implementation.json保存证据；文档收尾提交及终态CI记录到同批次delivery-final.json，安装包运行源码不变。
- mock18791及ADB reverse已关闭，WebView调试端口/forward已移除；正式Windows正常重开，默认1280x800，Android390x844。两仓库协议文档SHA256一致。
- 项目侧无未完成实现或发布项。手机实机覆盖安装、切网/后台、保存和语音由用户依docs/release/1.0.1.md验证；不得把模拟器UI验收写成实机通过。禁止再次运行真实收费生成探针。

## Toolchain
先加载 .codex/toolchains/env.ps1，再将 .codex/toolchains/node-v24.19.0-win-x64 加到PATH（env脚本本身不替换Node）。两端构建串行；最后必须生产Android包。公网脚本只可运行GET验证；已消耗唯一真实生成额度。
