# 应用内更新

Windows x64 使用 Tauri updater 2.14；Android arm64 使用现有 Kotlin 桥接中的
PackageInstaller。统一设置页通过受限原生命令调用更新器；Web 不开放安装能力。
更新服务是公开的 `while4234/renovel-releases` Releases 附件，无需服务器或客户端令牌。

## 用户流程

启动十秒后检查更新，原生层将检查时间持久化并限制为每天一次；手动检查不受此限制。
用户点击后才下载，下载完成校验 SHA-256、字节数以及平台签名。
Windows 使用当前用户 NSIS 安装，安装前再次验签并绑定签名中的版本，然后自动重启。
Android 再次核对实际包名、versionName、versionCode 和已安装 APK 签名，申请未知来源
授权后交给系统安装器。拒绝授权或取消安装不影响旧版，返回后可重试。

下载为完整轻量包，失败后重新下载，不进行差分、断点续传或降级。
小说、配置、凭据、皮肤和语音模型继续使用原有持久目录；更新缓存与数据分离。
安装前暂停听书并同步保存进度。前端可请求暂停已有改写/总结；最终安装命令仍检查
数据库中的运行任务/锁，未停止的图片任务或尚在落盘的请求会阻止安装。
未保存的皮肤编辑必须先保存或清空。

## 发布

加载本机工具链后运行以下步骤。原有 Windows 更新私钥和 Android 签名密钥必须保留，
不可为了重建机器而生成替代密钥。私钥不进入 Git、附件或日志；客户端仅携带公钥。

```powershell
npm.cmd run release:prepare -- 0.2.0
npm.cmd run build:desktop:installer
npm.cmd run build:android:release
# 安装并验收两端；Windows 完成旧版到新版升级测试
npm.cmd run check:ci
npm.cmd run release:check
npm.cmd run release:package -- docs/release/0.2.0.md
# 提交、推送并等待该提交 CI 成功后：
npm.cmd run release:publish -- .codex/acceptance-image/<run>/acceptance-receipt.json
```

`release:prepare` 同步根 npm、workspace 包、Cargo 和 Tauri 版本；Android versionCode
采用 Tauri 的 major×1000000+minor×1000+patch，限制 minor/patch≤999。
`release:package` 验证签名绑定版本、APK 证书和实际版本、LITE 标记，生成仅允许附件清单。
`release:publish` 只使用本机 gh 登录凭据，忽略宿主传入的 GITHUB_TOKEN/GH_TOKEN；
检查干净工作树、对应提交 CI、源码摘要和验收制品 SHA-256，先上传草稿，再发布最新版本。
已发布版本不可覆盖；下载校验失败须调查，修复以更高版本发布。

验收 JSON 必须包含 `sourceDigest`、`windowsSha256`、`androidSha256`，以及实际结果
`windowsNative`、`androidNative`、`windowsUpgrade`、`checkCi`。发布要求四项为 `passed`。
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
- `app_update_check(background?)`：检查固定端点，保留仍有效的已下载包状态。
- `app_update_download` / `app_update_cancel`：单任务下载、进度和取消，失败不留下可安装半包。
- `app_update_install`：仅安装内存中已检查版本对应的固定缓存文件，重复校验并检查运行任务。
- `app-update-state`：原生事件，宿主转发至 Workbench；Android 安装结果另由系统接收器记录。

更新说明始终以纯文本显示。缓存和清单中的 SHA-256 不替代签名：Windows 必须通过
Ed25519/minisign 验证，Android 必须与设备上现有签名一致。
