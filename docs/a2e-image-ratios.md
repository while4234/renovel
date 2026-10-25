# A2E 图像比例与模型配置

核对日期：2026-10-25。适用于通过 OpenAI Images 兼容协议接入的已知 A2E 模型。

## 原因与修复

旧版 `image_capabilities.rs` 仅为 GPT 系列配置多个尺寸；A2E 模型虽被识别为生图模型，仍沿用通用构造函数的第一个正方形尺寸。AI2API 已能把 OpenAI `size` 转换为 A2E 的宽高、比例或尺寸枚举，因此问题主要在 reNovel 的能力表和保存配置。

能力定义现在由 `crates/capabilities/src/images.rs` 统一提供。模型发现、保存、应用启动和同步导入使用同一套配置。数据保存在 SQLite `models.config_json.imageCapability`，包含尺寸、比例、参考图限制、官方链接、核对日期和配置版本；沿用现有备份与同步，不增加数据库 schema。

完整匹配已核对的模型名及 `-i2i`，允许中转站的 `:` 或 `/` 命名空间，实际发送的模型 ID 保持原样。不同网关使用同名模型可获得相同默认能力；明确提供的网关或人工限制优先。旧版可识别的系统正方形配置会升级，重复启动不会重复修改版本或哈希。未知模型不推测额外能力。

## 已核对范围

常见八种比例：**1:1、3:2、2:3、4:3、3:4、16:9、9:16、21:9**。

| 模型 | 本次提供的比例/尺寸 |
| --- | --- |
| `a2e` 自动模型 | 宽高参数支持上述八种比例的请求预设 |
| Seedream 4.5、5.0、5.0 Pro | 八种比例 |
| Wan 2.6、2.7、2.7 Pro | 八种比例 |
| Kling Image 3.0 | 八种比例 |
| Qwen Image 2.0、2.0 Pro、3.0 | 八种比例，使用官方 1K 尺寸枚举 |
| Qwen Image 3.0 Pro | 上述 1K 八项，加官方 2K 七项，共 15 个尺寸选项 |
| Flux 2 Pro | 七种比例，不包含 21:9 |

Qwen 1K：`1024x1024`、`1328x880`、`880x1328`、`1152x864`、`864x1152`、`1280x720`、`720x1280`、`1512x648`。

Qwen 3.0 Pro 2K：`2048x2048`、`2048x1365`、`1365x2048`、`2048x1536`、`1536x2048`、`2048x1152`、`1152x2048`。允许官方的 1365 像素尺寸，不再被通用八倍数校验错误拦截。

其他模型的像素预设用于兼容协议传递比例，不保证上游返回完全相同像素数。当前本地 AI2API 未完整转发 Seedream 的分辨率档位；本次不宣称支持所有分辨率档位。Flux 的 `custom`、`match_input_image` 特殊模式也不列入固定比例选项。

官方来源：[OpenAPI](https://video.a2e.ai/dev/openapi-spec)、[通用与 Seedream](https://video.a2e.ai/dev/text-to-image-api)、[Wan 2.6](https://video.a2e.ai/dev/wan-2-6-image-api)、[Wan 2.7](https://video.a2e.ai/dev/wan-2-7-image-api)、[Qwen](https://video.a2e.ai/dev/qwen-image-api)、[Kling](https://video.a2e.ai/dev/kling-image-api)、[Flux](https://video.a2e.ai/dev/flux-2-api)。

## 交互

- 切换模型自动选择该模型的 2:3 原生预设；没有 2:3 时选择最接近的竖屏，再选正方形或首个可用项。尺寸变化会清除旧提示词，防止旧构图要求进入新请求。原模型中手动选择比例仍然可用。
- 图片按实际大小完整保留。返回比例的相对误差不超过 2% 时不提示；例如 1024×1024 请求返回 1080×1080、16:9 返回另一分辨率，以及 Qwen 的像素取整。明显比例不同仍提示，不裁剪或自动重试。
- Android 模板名称的 Arco 外框和内部输入框统一为居中布局，避免 32px 外框包住最小 44px 输入框造成底部错位。

## 验证记录

- 本地 AI2API 模拟 HTTP 测试 49 项通过，103 项纯参数转换核对通过；未调用付费生图接口。
- Rust 工作区 441 项通过、1 项原有忽略；含配置保存/重开、旧配置升级、跨网关模型识别以及实际兼容请求携带非方形尺寸的 HTTP 测试。
- 最终前端 366 项通过、0 跳过；皮肤 25 项通过；类型检查、Rust 格式检查、契约检查（92 定义、35 HTTP、5 桥接命令）通过。
- Release m（`20261025m`，schema 28）按 Android → Windows 顺序构建并安装。两端真实 WebView 各轮换 13 个模型，核对 110 个尺寸选项和 2:3 默认值；分别重启后 13 份配置及哈希一致。Windows SQLite 直接读取确认全部配置含能力快照及来源版本。
- Windows 通过已保存连接真实读取 AI2API 目录：64 个图像候选，其中 50 个 A2E 条目（含别名和编辑模型）全部获得官方比例。此次没有发起付费生图调用；非方形请求传输由隔离 HTTP 服务测试覆盖。
- Android 使用 ADB 原始屏幕 PNG，核对 Seedream / Qwen / Flux 下拉列表，以及模板名称普通、聚焦、软键盘弹出三种状态。外框 44px，内外中心差 0。Windows 安装版 WebView 截图核对三个代表模型的完整选项；模板样式修改仅作用于移动布局。
- 两端安装资源与最终源码一致（HTML 比对资源链接，排除 Tauri 动态注入；JS/CSS 比对内容哈希）。模拟器中已安装 APK 与构建产物 SHA256 完全一致。Windows 安装 EXE 与构建 EXE 仅相差 Tauri 的三字节 NSIS 包类型标记。
- 每端 13 个临时模型已删除，原有模型与图片任务逐项保持一致。Windows 备份比对 70 张业务表完全一致，变化仅为临时模型删除记录及两张同步元数据表；没有改动小说、模板、图片或历史任务。

安装包：`apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`（36,858,810 字节，SHA256 `8324B2A7BDE3EEE865974570D97802DD5B109479E8C629B901CE79F271E81371`）；`target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe`（SHA256 `26AB63B046ECB7F688F0060778874B36AF0BFF25606CB061CB6C35B3D430F398`）。

本地截图与逐项结果位于忽略目录 `.codex/acceptance-image/20261025/m-native/{android,windows}/`；最终测试日志为 `m-ui-release.log`、`m-rust-tests.log`。早期并发截图抖动和一次额外串行测试进程停滞未算作通过，后续正式完整测试已全部通过。
