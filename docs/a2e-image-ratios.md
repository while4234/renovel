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
| Qwen Image 3.0 Pro | 1K 八种、2K 七种，按所选档位显示对应尺寸 |
| Flux 2 Pro | 七种比例，不包含 21:9 |
| Z-Image Turbo | 八种比例，仅文生图；兼容 `zimage`、`zimage-turbo`、`z-image` 旧名 |
| Nano Banana、Pro、2、2 Lite | 上述八种加 4:5、5:4，共十种比例 |
| Nano Banana 2.1 (`nano-banana-2-1`) | 上述十种加 1:4、4:1、1:8、8:1，共十四种比例 |

Qwen 1K：`1024x1024`、`1328x880`、`880x1328`、`1152x864`、`864x1152`、`1280x720`、`720x1280`、`1512x648`。

Qwen 3.0 Pro 2K：`2048x2048`、`2048x1365`、`1365x2048`、`2048x1536`、`1536x2048`、`2048x1152`、`1152x2048`。允许官方的 1365 像素尺寸，不再被通用八倍数校验错误拦截。

其他模型的像素预设用于兼容协议传递比例，不保证上游返回完全相同像素数。Nano Banana 新比例使用 `1024x1280`、`1280x1024`；2.1 额外使用 `512x2048`、`2048x512`、`256x2048`、`2048x256`。分辨率由独立选择框控制，不能从这组比例预设的长边推断档位。`auto`、Flux 的 `custom` / `match_input_image` 不属于固定比例预设。

AI2API 新目录只发布无供应商前缀的 19 个文生图、18 个图生图 ID。reNovel 按实际 ID 保留它们，仍识别旧 `a2e:` 前缀。自动模型的新图生图 ID 为 `a2e-i2i`，旧 `a2e:i2i` / `i2i` 继续识别，已保存操作绑定不改名。官方配置来源版本统一升至 3，未改动的旧版官方快照会补充分辨率；手动限制保持优先。所有配置通过既有数据库写入、启动和同步路径持久化。

## 分辨率

| 模型 | 可选档位（首项为客户端默认） | 兼容协议字段 |
| --- | --- | --- |
| A2E 自动、Z-Image Turbo | 1K、1080P、2K | `resolution` |
| Seedream 4.5 | 2K、4K | `resolution` |
| Seedream 5.0 | 2K、3K | `resolution` |
| Seedream 5.0 Pro、Kling 3.0、Flux 2 Pro | 1K、2K | `resolution` |
| Nano Banana Pro、2、2.1 | 1K、2K、4K | `image_size` |
| Qwen Image 3.0 Pro | 1K、2K | `size` 切换到官方像素枚举 |
| Nano Banana 基础版、2 Lite；Wan；其余 Qwen；当前 GPT/Grok 配置 | 默认（不可展开） | 不额外发送档位 |

Nano Banana Lite 固定 1K，基础版没有档位参数。Seedream 4.5／5.0 会将 1K／1080P 升至 2K，界面只展示不同的有效档位。Qwen 3.0 Pro 的 2K 不含 21:9；切换档位优先保持比例，无法保持时回到 2:3。

支持选择的模型总是显式发送所选档位，未指定时后端也选择最低有效档位。旧客户端已经明确传入 Qwen 2K 像素的请求保留其尺寸。A2E／Z-Image 按档位和宽高短边推定值中较高者计费，因此发送前会按比例缩小超过所选短边上限的预设，避免宽高无意抬高档位；不改变已保存的请求构图与原图。

分辨率元数据保存到 `models.config_json.imageCapability.resolution`，包含字段名称、支持的档位以及必要的档位专属尺寸。选择值随图片任务保存并参与请求和提示词上下文校验；没有该字段的旧记录保持原序列化和哈希。JSON 文生图和 multipart 图生图共用参数解析，非法档位和尺寸组合在发送前返回错误。

Nano Banana 2.1 最多 10 张参考图，其余四个变体最多 4 张；Z-Image Turbo 不提供图生图入口。不同版本的扩展比例不会相互继承，未知版本仍不推测。

官方来源：[OpenAPI](https://video.a2e.ai/dev/openapi-spec)、[通用、Z-Image 与 Seedream](https://video.a2e.ai/dev/text-to-image-api)、[Nano Banana](https://video.a2e.ai/dev/nano-banana-api)、[Wan 2.6](https://video.a2e.ai/dev/wan-2-6-image-api)、[Wan 2.7](https://video.a2e.ai/dev/wan-2-7-image-api)、[Qwen](https://video.a2e.ai/dev/qwen-image-api)、[Kling](https://video.a2e.ai/dev/kling-image-api)、[Flux](https://video.a2e.ai/dev/flux-2-api)。

## 交互

- 切换模型自动选择该模型的 2:3 原生预设；没有 2:3 时选择最接近的竖屏，再选正方形或首个可用项。尺寸变化会清除旧提示词，防止旧构图要求进入新请求。原模型中手动选择比例仍然可用。
- 图片按实际大小完整保留。返回比例的相对误差不超过 2% 时不提示；例如 1024×1024 请求返回 1080×1080、16:9 返回另一分辨率，以及 Qwen 的像素取整。明显比例不同仍提示，不裁剪或自动重试。
- 模型列表用鼠标或触屏展开时焦点留在展开按钮，不自动聚焦模型名或搜索框。只有主动点击搜索框才唤起键盘；方向键选项导航仍可用。
- 分辨率选择框在不支持切换时显示禁用的“默认”。切换模型重新选择最低档位和优先 2:3，手动切换档位清除过期提示词。
- Windows 和 Android 模板名称的 Arco 外框、内部输入框共用垂直居中布局；桌面保留 32px 高度，移动端保留 44px 触控高度，去除导致文字下沉的外框上下内边距。
- 已核对的纯文生图模型（Z-Image Turbo）在自动跟随模式下保持图生图 ID 为空；保存重开后继续跟随，切换到支持图生图的模型再恢复同名 ID。人工独立绑定不会被覆盖。

## 验证记录

- AI2API 本地纯参数转换核对 401 项通过，覆盖 22 个模型/别名及全部可选分辨率组合。隔离 HTTP 测试检查真实 JSON 和 multipart 发送字段、最低档位、非法参数提前拒绝；没有调用付费生图接口，也没有修改 AI2API 项目。
- Rust 全工作区 452 项通过、1 项原有忽略（`o-rust-final.log`）；最终参数上限调整后 provider 定向 3 项通过；最后新增的自动/手动空编辑绑定接口回归连同既有模型用例 3 项通过（`q-model-http.log`）。
- 最终前端 370 项通过、0 跳过（`q-ui-final.log`）；皮肤 25 项通过；类型、Rust 格式、diff 和契约检查通过（96 定义、35 HTTP、5 桥接命令）。
- Release q（`20261025q`，schema 28）按 Android → Windows 顺序构建并安装。两端真实 WebView 各轮换 22 个模型/别名配置，核对 195 个默认档位比例选项、所有可选分辨率、禁用的“默认”和 2:3 初始选择。Qwen 3.0 Pro 的 1K/2K 分别显示 8/7 个原生尺寸。
- Windows 使用已保存连接真实读取 AI2API 目录：44 个不重名、无供应商前缀的图像候选，其中 37 个 A2E 文生图/图生图条目全部获得官方能力。旧前缀的 3 个代表配置另外通过两端验收。
- Z-Image 在两端从真实目录选择时不会自动填入不支持的图生图 ID；临时配置通过实际保存、关闭重开，自动跟随状态和空编辑绑定保持一致。模型列表 API 同时返回已保存的跟随标记。
- Android 原始 ADB 屏幕截图与 Windows 安装版窗口截图确认模板名称普通和聚焦状态均居中：桌面外框 32px、安卓 44px，内外中心偏差均为 0。Android 展开模型列表后键盘隐藏，手动点击搜索框后键盘显示；方向键导航仍由渲染测试覆盖。
- 两端应用分别重启后，22 份模型配置及哈希保持一致。每端 22 个临时模型随后删除；Windows 原有 8 个模型/30 个图片任务、Android 原有 11 个模型/16 个图片任务保留；原有模型哈希与任务 ID 列表一致。没有改动小说、模板或图片内容。
- 最终安装资源与源码一致（HTML 比对资源链接，排除 Tauri 动态注入；JS/CSS 比对内容哈希）。已安装 Android APK 与构建产物 SHA256 完全一致；Windows 安装 EXE 与构建 EXE 仅相差 Tauri 的三字节 NSIS 包类型标记。

安装包：

- Android：`apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`，36,999,826 字节；SHA256 `97633A10A34EF73B9A63772FA0111B0A673BBD662C90E219712E8EA7D46ACC91`。
- Windows：`target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe`，8,039,204 字节；SHA256 `058560D4B6FAD3BDDB2F34A0AECD6E14603DB4C2918EA579316D3A2B2E146DCF`。

最终截图、持久化与清理结果在忽略目录 `.codex/acceptance-image/20261025/q-native/{android,windows}/`；参数记录 `q-payload-mapping.json`，安装包比对 `q-installed-packages.json`。旧 m/n/o/p 记录用于诊断，不作为本次最终安装包的验收结论。p 的一次读取过早已改为等待能力接口返回后再统计；最终两端均为 195 个选项。
