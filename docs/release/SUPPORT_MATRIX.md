# Platform support matrix

## 2.4.2 合并输出跨页阅读跳转修复（2026-12-20）

| 平台 | 已验证结果 | 未验证范围 |
| --- | --- | --- |
| Windows 桌面 | 2.4.2 LITE 便携程序、NSIS 安装包和更新签名已重新构建，版本、签名、哈希和无语音模型权重检查通过。便携程序 SHA-256 `73846206910310f1c6fddb9ac0e2777ce9712657a92137f0108ec994c8de23c1`，NSIS SHA-256 `a802ad3ac2c180d2e90951bf8457b7f70b9c8bebd451f0cef42f2d001a3a3351`。 | 按用户要求未安装 Windows 安装器，也未重复桌面功能测试。 |
| Android | 2.4.2 arm64 LITE APK 已重新构建，APK 签名、包名、版本和无语音模型权重检查通过。APK SHA-256 `249184ae52104e25fed2d168cea61111925ec10953b0f2d1119dc6f277824905`，沿用发行证书。 | 按用户要求未重复 Android 原生功能测试。 |
| 认证 Web | 2.4.2 UI 重新部署到环回、当前 WLAN `192.168.1.7:8791` 和公网入口。真实选择“女生宿舍”项目，在合并输出第 1 页末章点击“下一章”，章节列表切换为 `2 / 10`，下一页首章“第十章 带小白回家”和正文标题同步更新。 | 本轮未做移动设备真机测试。验收截图位于 `.codex/acceptance-image/20261220-pagination-fix/web-2.4.2-chapter-boundary.png`。 |

完整 `npm.cmd run check:ci`、`release:check -- --strict` 和双端重打包通过。源码提交 `77ba87b544a54099592da9f4263da3cc16399985` 的 [GitHub Actions CI](https://github.com/while4234/renovel/actions/runs/50604329657) 已成功。2.4.2 已发布至 [GitHub](https://github.com/while4234/renovel-releases/releases/tag/v2.4.2) 与 [Gitee](https://gitee.com/RondleLiu/renovel-releases/releases/tag/v2.4.2)，两站清单版本和 Windows/Android 哈希已用匿名请求复核。验收回执位于 `.codex/acceptance-image/20261220-pagination-fix/`。Windows 和 Android 原生安装验收按用户要求未重复执行。

## 2.4.1 项目包同名依赖去重（2026-12-20）

| 平台 | 已验证结果 | 未验证范围 |
| --- | --- | --- |
| Windows 桌面 | 2.4.1 LITE 便携程序、NSIS 安装包和更新签名已构建，版本、签名、哈希和无语音模型权重检查通过。便携程序 SHA-256 `9b130816a9d047fb283b4937529293a792739ce902c8e2dab156c12dbc0b7791`，NSIS SHA-256 `617360b992704d0a49ed4f7d63d76b01f18d838266c88cbd60aa0fe5c4c942a`。 | 按用户要求未安装 Windows 安装器，也未执行桌面功能测试。 |
| Android | 2.4.1 arm64 LITE APK 已构建，APK 签名、包名、版本和无语音模型权重检查通过。APK SHA-256 `44d863812203b9dd0c2889b193ffe0992e2e4fe04eedfe37e5c9c670e1cf9d7e`，沿用发行证书。 | 按用户要求未执行 Android 原生功能测试。 |
| 认证 Web | 已部署 2.4.1 服务和 UI。使用 `renovel-projects-1-91f4ae2f.zip` 真实导入后删除项目，再次导入成功。删除返回 204，删除后的项目不在列表，重新导入得到同一确定性项目 ID。9 个目标同名模板均只有 1 个可见目录项，模型总数没有增加。环回、当前 WLAN `192.168.1.7:8791` 和公网入口均通过部署校验。 | vivo 手机底部可点击状态采用用户手测结果，本轮保留动态可视区域适配并完成 Web 构建。 |

完整 `npm.cmd run check:ci`、`release:check -- --strict` 和双端构建通过。验收回执位于 `.codex/acceptance-image/20261220-v2.4.1-template-dedupe/`。

## 2.3.10 自动模式阶段恢复（2026-12-13）

| 平台 | 受影响范围与验收 | 未验证范围 |
| --- | --- | --- |
| Windows 桌面 | 2.3.10 NSIS 安装包升级已有 2.3.3 测试安装并启动，项目列表正常。安装包 SHA-256 `54b0b08ab41f6167f6631dc55bf46a3dcaf07e7f3dc4b3bce1777c40c4eb30b2`；已记录桌面启动截图。旧半自动快照/current automatic 设置的实际阶段路由由共享桥接回归覆盖。 | 桌面测试数据未包含网页案例项目，因此未在该测试库重放 672 章项目。 |
| Android | 2.3.10 UI 验收构建已装入 D 盘 AVD 并启动，工作台项目列表正常。验收 APK SHA-256 `9461a5a726cfca98fd30d0b81056f83b8fe942923a121c1c72498fd24e480b17`；正式 arm64 LITE APK SHA-256 `c3a80bd7d21d78b35f421e7f8de130959675fb6547e1fd1e8bffe1e72f4dc1b7`、版本码 `2003010`。 | 已知生产语音库与当前 x86_64 模拟器翻译环境不兼容，正式包未在该模拟器启动；Android 真机业务及语音由用户验收。 |
| 认证 Web | 部署的 2.3.10 `workbench/index.html?v=2.3.10-web` 已登录并打开原项目。观察到 672 章、总结 154、识别 7 章已完成，当前有识别任务和改写任务；项目持续运行。部署服务端 SHA-256 `354cde3b220632684a77346a51fc9cac338f6c9dde1e42c364f4762091c1dbb6`。 |

自动化测试不能替代安装验收。完整命令、三端界限、截图及制品哈希见 `.codex/HANDOFF.md` 与 `.codex/acceptance-image/20261213-v2.3.10/`。Android 正式包仍待真机验收。

2.3.10 已发布至 [GitHub](https://github.com/while4234/renovel-releases/releases/tag/v2.3.10) 与 [Gitee](https://gitee.com/RondleLiu/renovel-releases/releases/tag/v2.3.10)。源码提交 `c269ccf1032ad6f19279c0d2bf46c0086c2488e6` 的 [GitHub Actions CI](https://github.com/while4234/renovel/actions/runs/49098757977) 通过。双源附件匿名哈希及两端稳定清单已复核通过。发布脚本在末尾 Node `fetch` 读取 GitHub 最新清单时遇到 TLS `ECONNRESET`，代理重试仍失败；使用系统 `curl` 手动核对了 GitHub/Gitee 清单版本和 Windows/Android 哈希，Gitee 稳定版发现正常。

## 2.3.8 项目处理模式可编辑与 Web 字数分配修复（2026-12-13）

| 平台 | 已验证结果 | 未验证范围 |
| --- | --- | --- |
| Windows 桌面 | 共享项目设置弹窗现可切换自动/半自动模式，保存结果供后续任务使用。2.3.8 LITE portable SHA-256 `f3137ec5efd13f9c51897baf602da356711dc648833aff6c6396418c569871d6`；NSIS SHA-256 `4fb9ef98d2468e8ad567068e77fc706a70e54ed7fd07631d2c6042c13f8e34f0`；updater signature SHA-256 `a371b027daaf20e0a09e1af7b1f78b73f10b6c87cecb735d2e301c02972973ea`。 | 按用户此前要求未安装 NSIS 包或重复桌面功能验收；本次新模式变更由桥接回归、完整 CI 与正式构建验证。 |
| Android | 共用项目设置弹窗可切换模式，目录和新执行快照读取保存后的值。正式 arm64 LITE APK SHA-256 `bc2aca67788a6208cca9ff48f478bff1e5b7ece42a7a933ae5bbec1b2c80999c`，版本码 `2003008`，签名与现有发布证书一致。 | 按用户要求未重复 Android 原生功能或布局验收；APK 构建和签名检查已完成。 |
| 认证 Web | 2.3.8 UI/server 部署到本机、固定 LAN 与公网。三处登录状态均 `initialized: true`，未认证项目 API 保持保护；Workbench 入口 `index-BgQ00rP4.js?v=2.3.8-web1`、新版 React 包及旧版项目设置模块均 HTTP 200。LAN 地址保持 `http://192.168.1.8:8791/`。 | 浏览器停留在登录页，本轮未打开认证后的项目设置或实际项目。 |

完整 `npm.cmd run check:ci` 通过：UI 412 项通过、153 项按既有标记跳过，Skin 26 项、Rust 工作区、契约、类型检查和生产构建通过。处理模式读写、后续 execution snapshot、项目目录优先级、旧桥缓存刷新均有回归测试。`npm.cmd run release:check -- --strict` 与 `npm.cmd run release:package -- docs/release/2.3.8.md` 通过。Windows 安装器未安装；Windows 原生重复验收及 Android 原生验收按用户要求未执行。提交 `9fd36725d6d65897eaed92f5f386cbc9105edf66` 的 GitHub CI run `49009202622` 通过。2.3.8 已稳定发布到 [GitHub](https://github.com/while4234/renovel-releases/releases/tag/v2.3.8) 与 [Gitee](https://gitee.com/RondleLiu/renovel-releases/releases/tag/v2.3.8)，八个附件在双源匿名哈希复核及最新更新发现检查通过。认证后的 Web 项目操作仍未做，登录页和当前资源已核对。

## 2.3.7 字数分配模式入口修复（2026-12-12）

| 平台 | 已验证结果 | 未验证范围 |
| --- | --- | --- |
| Windows 桌面 | 公共旧版项目配置弹窗显示字数分配模式并从项目策略读取、保存。2.3.7 轻量便携程序和 NSIS 安装包已生成并通过严格发布检查。 | 用户要求不安装新安装包或重复桌面功能验收。 |
| Android | 公共旧版项目设置弹窗和新建 Wizard 均显示模式入口，模式随项目创建或更新提交。2.3.7 arm64 轻量 APK 已用现有签名验签，包名、版本码 `2003007` 和资源均已核对。 | 按用户要求不重复 Android 原生功能/布局验收。 |
| 认证 Web | 更新部署到本机、固定局域网及 `https://renovel.top/`。三个入口均返回 HTTP 200，Workbench 主入口带 `v=2.3.7`，项目弹窗、向导和进度脚本均以 `v=2.3.7` 请求。 | 自动输入用户提供的口令后，本机和公网登录均返回 `invalid credentials`，未能打开登录后的项目设置界面。未尝试其他口令。 |

实现回归覆盖旧版项目配置弹窗可见性、项目模式读取和保存、Android Wizard 入口及创建请求字段。完整 `npm.cmd run check:ci`、2.3.7 严格发布检查通过；缓存版本参数有 62 项 workbench 回归通过。用户此前确认桌面功能测试足够，本次未重复安装或人工验收。Web 登录后界面确认仍受无效口令阻塞。

## 2.3.6 手动队列请求顺序修复（2026-12-12）

| 平台 | 已观察结果 | 未验证范围 |
| --- | --- | --- |
| Windows | 2.3.6 便携程序和 NSIS 正式包已构建并严格校验。用户确认 2.3.5 电脑端字数分配功能测试成功。按用户要求未安装 NSIS 包，也未重复功能验收。 | 2.3.6 的队列调度修复未单独通过已安装 UI 操作复测。 |
| Android | 2.3.6 正式轻量 APK 已构建并验签。 | 按用户要求不重复 Android 原生/布局验收。 |
| 认证 Web | UI、服务器可由完整构建生成。 | 本地认证 Web 未登录，LAN profile API 端口 4317 被旧服务占用，未部署或执行登录后检查。 |

自动化回归：`npm.cmd run check:ci` 通过，UI 408 项通过 / 153 项跳过、Skin 26 项通过，Rust 工作区和构建通过。手动队列回归连续 50 次及随后 20 次均通过。精确提交 `74ee6b9fb1a99353c5c0007c6c3e6c3ec050dfe3` 的 GitHub Actions run `48968470799` 通过。2.3.6 已发布至 [GitHub](https://github.com/while4234/renovel-releases/releases/tag/v2.3.6) 和 [Gitee](https://gitee.com/RondleLiu/renovel-releases/releases/tag/v2.3.6)，八个附件的匿名下载 SHA-256、GitHub 最新清单与 Gitee 稳定版发现均通过。Windows 升级和 Android 原生验收按用户授权记录为 `not_run`，Windows 安装包未安装。认证 Web 未登录，未部署本版本。

## 2.3.5 按原文比例字数分配（2026-12-12）

| 平台 | 已观察结果 | 未验证范围 |
| --- | --- | --- |
| Windows | 用户确认电脑端功能测试成功。2.3.5 便携程序和 NSIS 正式包已构建并校验签名附件与哈希。按用户要求未安装 NSIS 包，也未重复运行桌面验收。 | Windows 功能测试结果为用户确认，本轮未在本机独立复现。 |
| Android | 正式轻量 APK 已构建并验签。停用语音的 UI 验收 APK 已安装到隔离 AVD，记录了 390×844 项目列表及向导步骤 1～4，并覆盖五种 Android 尺寸；AVD 数据目录在 D 盘。Android 功能和语音仍由用户验收。 | 用户要求本轮不重复功能验收。UI 验收截图未能到达字数分配控件的完整可见状态。 |
| 认证 Web | 2.3.5 UI 与服务器生产产物已构建。本机 LAN UI 显示 Web 管理口令登录页。 | 管理口令未输入，因此没有进行登录后的 Web 功能检查。现有 4317 API 端口已有另一服务占用，2.3.5 API 未在本机 LAN profile 启动。 |

自动化回归：全量 `npm.cmd run check:ci` 通过。预算测试 11 项、工作台执行回归 77 项、Rust 预算测试 7 项通过，设置和服务端 provider-wire 测试各 1 项通过。Windows 与 Android LITE 产物通过严格发布包检查；Windows 安装包按用户要求未安装。认证 Web 部署与登录后检查待完成。

## 2.3.4 手动改写队列与 70% 质量下限（2026-12-12）

| 平台 | 已观察结果 | 未验证范围 |
| --- | --- | --- |
| Windows | 2.3.4 `target/release/renovel-native.exe` 启动和重开通过，页面仍显示 14 个项目。截图为 1282×802 像素。 | 本次未执行 NSIS 原位升级或在目标项目触发手动改写。截图见 `.codex/acceptance-image/20261212-v2.3.4-rewrite-quality/windows-1282x802-launch.jpg`。 |
| Android | 停用语音的验收 APK 已安装，390×844 工作台可见。启动时一次系统 UI 无响应提示在选择等待后恢复。正式轻量 APK 随后重新构建并验证签名。 | 已知 x86 模拟器不能启动正式 ONNX 语音运行库。验收 APK 不验证语音或实际改写队列。两张截图、APK 和启动日志见 `.codex/acceptance-image/20261212-v2.3.4-rewrite-quality/`。 |
| 认证 Web | 2.3.4 服务和 UI 已部署至环回、固定局域网和 HTTPS。三处登录入口、认证保护和工作台脚本哈希均通过检查。认证后打开 `女生宿舍` 第五页并发出两次手动重写请求，随后工作台回到空闲且无活动模型请求。 | 项目内容呈现学生/宿舍场景及明确性描写，角色年龄无法确认，因此没有继续触发其余八次请求。最终统计为 1 个失败、6 个字数不足。该部分操作不能证明 10 章 FIFO 验收通过。记录见 `.codex/acceptance-image/20261212-v2.3.4-rewrite-quality/web-deployment.json`。 |

自动化回归与构建：`npm.cmd run check:ci` 通过，UI 405 项通过 / 153 项跳过、Skin 26 项通过，Rust 工作区通过。新加的十章并发补位、失败释放队列、关闭竞态及 699/700 边界测试均在完整套件中通过。源码提交、Windows 升级验收、实际认证 Web 流程和双源发布仍未完成。

## 2.3.3 项目进度包与视频通知（2026-11-30）

| 平台 | 已观察结果 | 验收范围 |
| --- | --- | --- |
| Windows | 用原位更新的安装版通过系统保存窗口导出实际工程。精简包比初次导出的包小约 79%，原文、当前改写与断点逐项核对一致。重开时原有项目目录一致。 | 导出、文件校验与五种窗口尺寸 |
| Android | 在模拟器中安装验收包，经系统文件选择器导入 Windows 生成的精简 ZIP，打开原文章节。另用正式轻量 APK 验证系统更新入口。 | 模拟器界面包停用语音。真机安装和语音仍由设备验收。 |
| 网页 | 390×844 认证环境实测同一 ZIP 的导入、阅读、当前审批与断点、重新导出和重启后重新登录。验证视频通知清理、任务恢复入口和六种皮肤状态。固定局域网和 HTTPS 提供同一新版资源。 | 实际管理账号只核对登录入口。2.3.2 导入兼容性通过隔离服务验证。 |

尺寸、截图、签名和更新清单的回执见本机 .codex/acceptance-image/20261130-v2.3.3-project-transfer/。

## 2.3.2 视频首帧正脸构图（2026-11-30）

| 平台 | 验证结果 | 待验证 |
| --- | --- | --- |
| Windows | 从 2.3.1 原位升级并启动。场景视频和定制视频均可选用画风未知的立绘直接起草。合成模型收到正脸规则并生成首帧，重启后可读取草稿和图片。五种尺寸共留存 20 张截图，原有 90 个项目核对一致。 | 用户真实剧情和图片模型效果 |
| Android | 已安装停用语音的模拟器验收包，两个入口覆盖五种尺寸及 320×280，恢复 390×844。正式签名包进入 Android 系统更新确认。 | 真机升级、实际生成和语音 |
| 网页 | 390×844 隔离认证环境通过两个入口的未知画风立绘选用、提示词生成和首帧生成。服务器重启后重新登录可读取模型、草稿和首帧。公网与固定局域网均已更新并通过登录入口及资源哈希核对。 | 实际管理账号登录后的业务流程 |

截图和尺寸回执见本机 .codex/acceptance-image/20261130-v2.3.2-first-frame/。

## 2.3.1 自动起草视频提示词与首帧预览（2026-11-30）

| 平台 | 验证结果 | 待验证 |
| --- | --- | --- |
| Windows | 从原安装 2.3.0 升级。场景视频和定制视频在五种尺寸下通过单次点击、识图结果与提示词显示及横竖图预览。重开后草稿可读取，原有 90 个项目保留。 | 用户真实剧情和模型调用 |
| Android | 安装专用界面包验证两种视频入口、原图比例和窄屏滚动。覆盖五种尺寸及 320×280，恢复 390×844。正式包通过系统更新确认。 | 真机升级、业务和语音 |
| 网页 | 390×844 隔离认证浏览器实际上传首帧、点击一次起草、查看首帧。重启后重新登录，草稿和默认识图模型可读取，加密配置可导出并回导。公网及固定局域网已部署同一新版，内置浏览器打开两处登录页。 | 实际管理账号登录后的业务流程 |

截图、尺寸和流程记录见本机 `.codex/acceptance-image/20261130-v2.3.1-video-preview/`。

## 2.3.0 首帧识图和网页部署（2026-11-30）

| 平台 | 验证结果 | 待验证 |
| --- | --- | --- |
| Windows | 已从 2.2.0 升级。用安装后的程序完成首帧上传、两步提示词和重开读取，原项目 ID 集合及数据库完整性检查一致。五种尺寸验证了场景视频、定制视频和默认识图模型。 | 用户真实剧情和视频生成 |
| Android | 安装专用界面包验证五种尺寸及 320×280 矮屏。签名正式包打开系统更新确认。 | 真机安装、业务流程和语音 |
| 网页 | 固定局域网和公网提供同一新版文件。内置浏览器打开两处登录页，公网按 390×844 核对。隔离认证环境通过首帧上传、分模型起草、重启后登录和默认识图模型配置包导出。 | 真实账号登录后的业务验收和物理手机同网访问 |

## 2.2.0 项目包和视频流程（2026-11-29）

| 平台 | 已观察结果 | 验收范围 |
| --- | --- | --- |
| Windows 桌面 | 升级并启动 2.2.0，原有 90 个项目保留。导入 Web 生成的双项目 ZIP，读取已恢复章节，经系统保存对话框另存。最终安装包重开后项目可见。 | 五个尺寸截图采于弹框居中调整前。最终安装包打开后，测试程序触发的系统防火墙提示挡住本轮原生尺寸复测。 |
| Android | 已安装模拟器验收包。系统文件选择器导入 Windows ZIP、恢复章节并另存为可回导的 ZIP。最终模拟器界面包覆盖五个尺寸和 320×280，恢复 390×844。 | 正式 APK 通过系统更新确认入口。模拟器使用停用语音的界面包。真机业务与语音由用户验收。 |
| 认证 Web | 已升级认证网关的服务与界面，核对部署文件哈希和匿名拒绝。1280×800 和 390×844 的隔离认证浏览器完成批量导入导出、安卓 ZIP 回导、通知清理和重新登录。 | 应用内浏览器实测本地管理口令登录页。账号内的工作台以隔离认证数据验证。 |

首帧读图、角色过滤、JPEG 上传和视频通知保留行为另由服务端及浏览器测试覆盖。LinSeek 上传使用模拟接口。验证记录位于 `.codex/acceptance-image/20261129-v2.2.0-project-archives/`。

## 2.1.1 视频资产与排队回执（2026-11-29）

| 平台 | 已观察结果 | 验收范围 |
| --- | --- | --- |
| Windows 桌面 | 从 2.1.0 安装目录升级至 2.1.1，原有 90 个项目保留。定制视频已实际上传首帧，切换页签后恢复所选图片。使用已上传首帧连续两次提交，服务端返回独立任务，按钮旁显示回执。 | 已安装界面的五个尺寸均观察到独立资产页签和两个一键生成入口的排队提示。布局使用固定测试数据，真实队列提交使用验收用模型，不消耗生成额度。 |
| Android | 已安装模拟器界面验收包，完成五种尺寸与 320×280 窄高窗口的资产和提示检查，恢复 390×844。正式 APK 进入系统更新确认后取消。 | 验收包停用语音。正式包、真机上传和业务操作由用户验收。 |
| 认证 Web | 已向本地认证网关部署 2.1.1 界面并匹配静态文件哈希，匿名视频任务请求返回 401。隔离认证浏览器在 1280×800、390×844 验证两个入口的上传、排队与分类，回执通过日间、夜间、系统和浅深玻璃主题检查。 | 现有网关 API 合约兼容，沿用运行中的服务。应用内浏览器已到达登录表单，实际账号需要管理口令登录。 |

截图、制品校验和网关记录见本地 `.codex/acceptance-image/20261129-v2.1.1-video-assets/`。

## 2.0.0 媒体任务和视频全屏（2026-11-29）

| 平台 | 已观察结果 | 验收范围 |
| --- | --- | --- |
| Windows 桌面 | 使用正式安装包升级原安装，87 个项目保留。图片和视频任务页签可切换，视频任务可打开所属项目的「媒体工作台 → 视频记录」。已观察 1280×800 窗口和 2560×1440 全屏。用户确认手动验收通过。 | 其他桌面窗口尺寸未逐项采集。生产窗口的最小宽度为 960 CSS 像素。 |
| Android | 模拟器已安装验收版并采集五个尺寸，横屏和竖屏实际点按进入、退出全屏，保持同一视频和进度。使用正式签名 APK 进入系统升级确认并取消。 | 正式包保留语音运行库。x86 模拟器使用停用语音的验收包，正式包的手机升级和业务操作由用户验收。 |
| 认证 Web | 最终静态文件已部署到本地 Web，通过认证测试数据验证两个任务页签、项目跳转、Range 视频读取、桌面和移动浏览器全屏与退出。退出后播放位置保持。 | 实际用户项目的浏览器验收等待管理口令登录。测试覆盖已部署前端和隔离数据。 |

截图、尺寸和制品签名证据保存在本地 2.0.0 验收批次中。

## 1.0.21 场景视频验收（2026-11-29）

| 平台 | 已观察结果 | 待验证 |
| --- | --- | --- |
| Windows 桌面 | 安装和升级至 1.0.21，保留 86 个项目。指定项目实测文生视频、场景插图首帧和手动上传首帧，三者均自动起草并保存 480p MP4，其中手动首帧选择 12 秒。已看到 1280×800 工作台。 | 桌面其他任务空闲后补拍其余可达到的尺寸，验证播放器和重开。生产窗口的最小宽度为 960 CSS 像素。 |
| Android | 安装模拟器 UI 验收包，五尺寸及 320×280 输入状态已采集。照片选择器上传和预览成功。正式 APK 的系统更新确认和取消已验证。 | 正式 APK 保留语音运行库，受 x86 模拟器 ONNX 转译限制。应用内更新传输和手机业务功能待验收。 |
| 认证 Web | 新版部署到本地 Web。生产服务可执行文件以测试数据通过登录、首帧上传、两种草稿及重启后的会话失效和重新登录。 | 管理口令登录后在指定项目中验证浏览器界面和真实生成。 |

功能、持久化和 Web 读取策略说明见[场景视频](../scene-video.md)。验收截图与制品校验记录保存在本地验收批次中。

## Web task panel themes (2026-10-30)

- Web: task panel, command notices and warning/failure presentation now use shared
  skin tokens, including translucent custom surfaces. Real Chrome contrast and
  theme-switching regression passed; authenticated HTTPS screenshots use only
  temporary in-memory previews of day/night and light/dark custom themes.
- Windows/Android: this component is installed only by the Web host. Shared skin
  runtime, native layouts and delivered 1.0.5 packages are unchanged; native
  compatibility tests remain part of the full local gate. No new installed-native
  acceptance or physical-phone theme verification is claimed for this Web fix.
- Saving/uploading test skins on the public site was rejected by automatic
  approval review. The safer visual check does not persist settings and confirms
  reload restores the original selection. Full settings persistence is outside
  this appearance-only follow-up; the user account/configuration is unchanged.

## 1.0.5 merge/export and Web loading acceptance (2026-10-30)

| Surface | Observed result | Limit |
| --- | --- | --- |
| Windows installed 1.0.5 | Original-only TXT saved through the native chooser; illustrated EPUB contains one cover plus three other images; 12 projects, 19 models and defaults preserved after upgrade/reopen. Five requested CSS sizes captured and reviewed. | Controller-size acceptance is recorded separately from the OS window. A test-script position restore error was corrected and the real window was rechecked; no native layout CSS change. |
| Android | Signed production arm64 package rebuilt. Separate installed emulator-ui build passed the five-size non-speech layout matrix and was restored to 390x844. | Production ONNX/ARM translation prevents the production APK starting on this x86 emulator. UI-only APK is never distributed. Phone business functions and speech remain user-owned. |
| Authenticated Web | Final UI/server deployed at HTTPS origin. 457-chapter original-only TXT/EPUB downloads; equal original/export counts; cover retained. Image revisits reuse existing downloads. Real configured automatic task generated and persisted rewritten chapters; one neutral cover generation succeeded while navigating pages. | Public network and provider latency still apply. Gateway truncation has a deterministic local reproduction and proxy mitigation, with bounded read recovery; no write replay. No configuration import was repeated. |

Retention/invalidation boundaries and proxy evidence are documented in
[Web loading audit](../deployment/web-loading.md). Post-acceptance `check:ci`
passed (UI370, skin26, Rust559; 134 optional UI skips and two ignored Rust tests).
The ignored `20261030-v1.0.5-merge-output` batch contains artifact hashes, native
matrices, exports and actual public-network receipts. Publication status and
exact-commit CI are maintained in the handoff and Git notes.

## Web task refresh follow-up (2026-10-30)

Authenticated Web now observes task metadata independently of model requests,
shows persisted failure causes and connection-status timestamps, and acknowledges
retries immediately. Public mobile/desktop browser checks cover navigation,
paused tasks, failure visibility and retry preparation. Generation tests were
initially stopped after the quota report; a later one-scene retry was explicitly
authorized after quota restoration, as recorded below. Native 1.0.5 packages
and layouts remain unchanged; compatibility regressions cover the Web guards.
See the loading audit and final receipts for measured latency and the remaining
browser-owned execution limit.

### Scene retry state correction

Web Start/Retry resets failed observation metadata only, retaining successful
scene products and allocations. Late pre-reset polls cannot restore old errors.
The selected chapter and task panel show individual scene ordinals, counts and
errorInfo. Retry budgets/queueing/generation continue to use the shared executor;
native 1.0.5 packages and layouts are unchanged by these Web guards.

The verified Web candidate is deployed (entry index-DDVd0X51.js). Actual HTTPS
restart/login checks retained 19 models and 15 published chapters. Read-only
acceptance shows 4 failed chapters/5 failed scenes and specific selected-scene
errors; all four tested Web viewport sizes have no horizontal overflow.
Local check:ci passed (UI376, skin26, Rust559; 135 optional UI skips/2 Rust ignored)
and the explicit Chrome observer fixture passed. The user-authorized live retry
reset one failure to pending and retained its successful sibling; only the
failed scene was requested (two attempts), with no allocation regeneration.
Both returned HTTP 502 and the exact scene returned to failed. Reset/reuse and
failure visibility passed; provider recovery/new publication did not. The
ignored live receipt retains those distinct outcomes.

## Current Web parity audit (2026-10-30)

See [the three-platform feature comparison](web-parity-2026-10-30.md) for current
Web fixes, actual HTTPS/browser evidence and native-only exceptions. Windows and
Android 1.0.5 are delivered; subsequent Web-only changes do not replace their
packages. Web configuration import/export and durable credentials now have
equivalent implementations; Web settings use server-managed updates. The table
below is historical first-release evidence, not the current native release status.

## Historical first-release baseline

The 2026-10-01 scope decision makes Windows Web, Windows desktop, and Android
the only first-release gates. Evidence is recorded per platform; one platform's
result never substitutes for another's.

| Platform | Gate status | Verified in this checkout | Not run / residual limit |
| --- | --- | --- | --- |
| Windows Web (browser) | **local evidence pass** | `npm.cmd run test:e2e`; secure-router authentication/CSRF/SSRF tests; `npm.cmd run test:pr24-flow`; Web server/UI artifact and checksums | Public HTTPS reverse-proxy deployment, external DNS, and live-provider request require an authorized environment and were not run. |
| Windows desktop | **local evidence pass** | `npm.cmd run build:desktop`; PR-20 launch, close/reopen, single-instance, directory safety, and Windows credential-store evidence; checksum for `renovel-native.exe` | Portable EXE is available; Tauri installer packaging and code signing remain optional and are not claimed here. |
| Android | **direct artifact evidence; wrapper blocked** | PR-21 direct Gradle arm64 debug APK, emulator install/launch/force-stop/relaunch/trim smoke; checksum when artifact is present | `npx.cmd tauri android build` remains `BLOCKED_PLATFORM` at Windows `jniLibs` symlink creation. SAF picker, Keystore round-trip UI, neutral UI flow, and real hardware were not run. |
| macOS | **deferred** | None | No macOS runner, signing, or device acceptance. |
| Linux | **deferred** | None | No Linux runner, desktop session, or package acceptance. |
| iOS | **deferred** | None | No iOS implementation, signing, simulator, or device acceptance. |

“Local evidence pass” means the available Windows build and provider-free
runtime gates passed. It does not authorize public deployment, purchase,
signing, or a claim that an unavailable platform was tested. The release is
not published by this repository task.
