# 开发与构建

[返回首页](../README.md)

需要 Node.js 24.19.0 或更高版本、npm 11.7.0 或更高版本、Rust，以及对应平台的原生构建工具。Windows 项目本机环境可加载 `.codex/toolchains/env.ps1`，其他机器请按平台文档配置工具链。

```powershell
npm.cmd ci
npm.cmd run check:ci
```

`check:ci` 对齐持续集成：格式、类型、契约、界面/皮肤/Rust 单元测试、服务与界面构建。可选浏览器测试需要配置 Playwright；跳过的浏览器测试不能视为原生验收。

## 原生包

Windows 与 Android 必须串行构建，两者共用界面输出目录：

```powershell
npm.cmd run build:desktop:installer
npm.cmd run build:android:release
npm.cmd run release:check
```

正式包统一为无语音模型权重的轻量包，保留语音运行库。不得更换既有应用身份、更新签名或 Android 签名密钥。每次修改逻辑或界面都需要安装两端进行规定验收；尺寸矩阵、模拟器语音限制和验收记录以根目录 AGENTS.md 为准。

Windows 安装程序在 `target/release/bundle/nsis/`，便携程序为 `target/release/renovel-native.exe`；Android arm64 正式包在 `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`。

模拟器专用的 `npm.cmd run build:android:ui-acceptance` 仅用于本机非语音界面验收，绝不发布。发布前必须重新构建生产 Android 包。

## Web 开发

启动服务与界面：

```powershell
$env:RENOVEL_DATA_DIR = "$pwd/.renovel-data"
$env:RENOVEL_BIND = "127.0.0.1:4317"
$env:RENOVEL_ALLOWED_ORIGIN = "http://127.0.0.1:5173"
cargo run --release -p renovel-server
# 另一终端
npm.cmd --prefix apps/ui run dev
```

首次访问设置本地管理密码。部署时使界面与 API 位于同一 HTTPS 来源，详见 [Web 部署](deployment/web.md)。便携与原生安装包内嵌界面，不需要另外启动开发服务。

## 发布和恢复

版本准备、验收、签名、两站发布及匿名哈希验证见 [应用内更新](app-updates.md)。不得覆盖稳定版附件；修复已发布包须提高版本号。数据库不支持降级打开更新格式，备份恢复见[操作说明](operations/migration-backup-recovery.md)。
