# 应用内更新

Windows x64 使用 Tauri updater 2.14；Android arm64 使用现有 Kotlin 桥接中的
PackageInstaller。统一设置页通过受限原生命令调用更新器；Web 不开放安装能力。
更新服务是公开的 GitHub `while4234/renovel-releases` 和 Gitee
`RondleLiu/renovel-releases` 发行版附件，无需服务器或客户端令牌。

## 更新源

设置页可选“自动选择（优先国内源）”“Gitee 国内源”“GitHub”，偏好保存在本机，重启后保留。
自动模式先检查 Gitee，连接或清单读取失败后检查 GitHub。下载发生网络错误时，只重试
同一清单里声明的另一来源，保持版本、大小、哈希和签名不变；校验失败直接拒绝安装。
手动选择只使用指定来源。下载或安装期间不能切换；其他状态切换后清除旧检查结果并重新检查。

Gitee 通过匿名发行版列表选择最新稳定版，再读取该版本的清单附件；预发布不会进入
正式更新入口。两端共用相同清单和同一批签名安装包，清单含固定版本的 Gitee 附件地址。
原生层限制仓库、版本路径和 HTTPS 跳转域名（Gitee 的附件跳转至 `foruda.gitee.com`）。
前端只提交选项名称，不能指定自定义网址或本机安装路径。

Gitee 官方免费附件额度为单附件100MB、单仓库附件总量1GB；当前轻量包约44MB/版。
发布脚本限制单附件大小；接近仓库总配额时应审核旧版附件再清理，不自动删除已发布版本。
国内源减少对 GitHub 网络的依赖，但可用性仍受运营商和 Gitee 服务状态影响。
[额度说明](https://help.gitee.com/questions/Gitee产品配额说明)、
[官方发行版 API](https://gitee.com/api/v5/swagger)。

## 用户流程

启动十秒后检查更新，原生层将检查时间持久化并限制为每天一次；手动检查不受此限制。
用户点击后才下载，下载完成校验 SHA-256、字节数以及平台签名。
Windows 使用当前用户 NSIS 安装，安装前再次验签并绑定签名中的版本，然后自动重启。
Android 再次核对实际包名、versionName、versionCode 和已安装 APK 签名，申请未知来源
授权后交给系统安装器。拒绝授权或取消安装不影响旧版，返回后可重试。

从 1.0.0 起，Windows 与 Android 正式安装包及更新包均不附带语音模型权重，保留完整语音运行库。首次启动不下载模型，用户在听书的“音色与模型”中按需选择下载。

下载为完整轻量包，失败后重新下载，不进行差分、断点续传或降级。
小说、配置、凭据、皮肤和语音模型继续使用原有持久目录；更新缓存与数据分离。
安装前暂停听书并同步保存进度。前端可请求暂停已有改写/总结；最终安装命令仍检查
数据库中的运行任务/锁，未停止的图片任务或尚在落盘的请求会阻止安装。
未保存的皮肤编辑必须先保存或清空。

### 旧测试包与手机升级验收

为验证第一次应用内升级，另备 `Renovel_0.1.1_phone-update-test.apk` 作为测试起点：
沿用现有包名和签名、保留正式语音运行库，只将版本设为0.1.1，使用真实公开更新源。
该测试包用于早期升级验收。现在直接保留已安装版本，在“设置 → 应用更新”检查当前正式版。
它作为 GitHub 预发布附件提供，不进入稳定更新入口，也不是停用语音的模拟器验收包。
若手机已经安装0.2.0或更高版本，直接保留当前版本，等下一版本测试；不要卸载数据或降级。
真实手机的安装确认、重开后数据和语音功能由用户验证。

## 发布

加载本机工具链后运行以下步骤。原有 Windows 更新私钥和 Android 签名密钥必须保留，
不可为了重建机器而生成替代密钥。私钥不进入 Git、附件或日志；客户端仅携带公钥。

```powershell
npm.cmd run release:prepare -- 1.0.1
npm.cmd run build:desktop:installer
npm.cmd run build:android:release
# 安装并验收两端；Windows 完成旧版到新版升级测试
npm.cmd run check:ci
npm.cmd run release:check
npm.cmd run release:package -- docs/release/1.0.1.md
# 本机首次发布时授权 Gitee（仅发布者需要）：
npm.cmd run release:auth:gitee
# 提交、推送后可先发布，随后完成完整检查与该提交的远端 CI：
npm.cmd run release:publish -- .codex/acceptance-image/<run>/acceptance-receipt.json --publish-before-ci
```

`release:prepare` 同步根 npm、workspace 包、Cargo 和 Tauri 版本；Android versionCode
采用 Tauri 的 major×1000000+minor×1000+patch，限制 minor/patch≤999。
`release:package` 验证签名绑定版本、APK 证书和实际版本、LITE 标记，生成仅允许附件清单。
可选 `--promo-video <mp4>` 添加不超过 80 MiB 的 MP4 宣传视频，纳入两站附件及 SHA-256 校验。视频不进入应用更新清单，客户端仅下载安装包。
GitHub 发布使用本机 gh 登录凭据，忽略宿主传入的 GITHUB_TOKEN/GH_TOKEN。
Gitee 使用仅授权发布仓库 projects 范围的仓库级令牌；授权命令隐藏输入，并用 Windows
DPAPI 加密保存到当前用户的本机目录。发布脚本可另从 `GITEE_TOKEN` 环境变量读取，
不打印令牌，也不将令牌加入源码或客户端。不要把令牌放在命令行参数或聊天中。

`release:publish` 检查干净工作树、对应提交 CI、源码摘要和验收制品 SHA-256。
2026-10-30 起按用户要求优先发布双端安装包，再完成耗时的完整回归和远端 CI。
`--publish-before-ci` 允许尚未结束的 CI；完整本机检查尚未完成时，回执必须明确记录
`checkCi: pending`。已失败的本机或对应提交 CI 仍会拒绝发布。版本、签名、包完整性、
原生就绪及双源附件校验保持必需；发布后继续检查到终态，缺陷用更高版本修复。
仅发布工具或文档改动可复用已验证的原生包，重新打包绑定源码摘要。未传此参数仍要求 CI 通过。
先上传 GitHub 草稿及 Gitee 预发布，完整校验附件，再开放两边的稳定入口并匿名复核下载。
Gitee 没有私密 Release 草稿：准备阶段附件公开，但预发布被客户端过滤。两站无法原子
发布；若第二站发布失败，重新运行同一命令可继续，已发布附件必须与本机验收哈希一致，
脚本不会覆盖稳定版本。修复安装包须使用更高版本。

当用户明确授权不安装 Windows 正式包并直接上传时，验收回执必须保留真实状态
`windowsUpgrade: not_run`，并设置
`windowsUpgradeSkipReason: user_requested_no_installer_install`。使用
`--allow-windows-upgrade-skip` 显式发布此回执。此授权不代表升级验收通过，也不放宽
Windows 功能结果、签名、哈希、源码或 CI 校验。Android 验收按下方单独的授权规则处理。

当用户明确确认电脑端功能测试足够且要求不重复验收时，可将未执行的 Android 验收记录为
`androidNative: not_run` 和
`androidAcceptanceSkipReason: user_confirmed_desktop_test_sufficient`，并显式传入
`--allow-android-acceptance-skip`。这只记录用户授权的未执行状态，不代表 Android 验收通过，
也不放宽正式 APK 的版本、签名和哈希校验。

若发布机器已经配置 `HTTP_PROXY` / `HTTPS_PROXY`，但 Node 下载 GitHub 附件仍超时，
可在执行发布命令的终端设置 `$env:NODE_USE_ENV_PROXY='1'`，让 Node 使用现有代理环境。
这只影响本机发布进程，不修改系统网络设置；重试发布会复核已发布文件，不覆盖稳定附件。
本次已验证此恢复流程。[Node 官方说明](https://nodejs.org/api/cli.html)

验收 JSON 必须包含 `sourceDigest`、`windowsSha256`、`androidSha256`，以及实际结果
`windowsNative`、`androidNative`、`windowsUpgrade`、`checkCi`。通常四项均须为 `passed`。
只有当前交付获得用户明确授权时，才可按上面的记录方式将 `windowsUpgrade` 设为 `not_run`，
并显式传入跳过参数。
截图、尺寸/DPR/safe-area、测试步骤、日志和已知限制保存在同目录。只记录实际结果，
不能把测试通过当作原生验收。Android 完整业务功能仍由用户验收。

2026-10-28 用户授权本次交付的例外：若 Android 模拟器启动失败，可使用浏览器或已安装
Windows 应用按 Android 尺寸进行替代布局验收。此时记录 `androidNative: blocked`、
`androidLayout: passed`、`androidLayoutMethod: desktop-emulation` 或 `browser-emulation`、
`androidFallbackAuthorized: true`，保留模拟器失败证据；发布命令须显式传入
`--allow-android-layout-fallback`。替代截图不得标称 Android 原生验收。

同日已验证更优的模拟器路径：`npm.cmd run build:android:ui-acceptance` 生成仅停用
Android 语音引擎引用的原生验收包，可在原模拟器启动，测试非语音布局和安装入口。
记录 `androidNative: blocked`（正式包的已知 ONNX 转译崩溃）、`androidLayout: passed`、
`androidLayoutMethod: emulator-ui-build`、`androidFallbackAuthorized: true`，并在
`androidUiBuild` 中保存 `artifact`、`sha256`、`speechDisabled: true`、实际
`installEntry: passed`；此路径发布参数为 `--allow-android-ui-acceptance`。
验收包不能发布，正式 APK 必须另行重建并保留语音库；手机功能验收仍由用户执行。
尺寸矩阵和后续维护规则见根目录 `AGENTS.md`。

## 隔离测试

Rust `update-test-source` feature 配合编译期 `RENOVEL_UPDATE_TEST_BASE` 仅供隔离测试。
它允许显式指定的测试源，产物包含测试标记，发布脚本拒绝这些产物。
正式构建不启用该 feature；客户端不读取运行时环境变量或前端传入的更新地址。
公开正式清单只接受稳定版本和具体版本标签下的官方仓库附件。

## 原生接口

- `app_update_status`：当前版本/平台、状态、发布信息、已下载字节、检查时间和提示。
- `app_update_set_source(source)`：只接受 auto/gitee/github，保存偏好并清除旧候选；忙碌时拒绝。
- `app_update_check(background?)`：检查固定端点，保留仍有效的已下载包状态。
- `app_update_download` / `app_update_cancel`：单任务下载、进度和取消，失败不留下可安装半包。
- `app_update_install`：仅安装内存中已检查版本对应的固定缓存文件，重复校验并检查运行任务。
- `app-update-state`：原生事件，宿主转发至 Workbench；Android 安装结果另由系统接收器记录。

更新说明始终以纯文本显示。缓存和清单中的 SHA-256 不替代签名：Windows 必须通过
Ed25519/minisign 验证，Android 必须与设备上现有签名一致。
