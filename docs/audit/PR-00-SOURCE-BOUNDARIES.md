# PR-00 来源、证据与未知项

## 已知事实

1. 用户合同源 Markdown 的 SHA-256、50 个内嵌文件及其镜像路径见 [`PR-00-MATERIALS.md`](PR-00-MATERIALS.md)。
2. UI.zip 可枚举出 25 张 PNG；`UI_MAP.md` 只映射截图中可见的功能/状态。
3. 旧 JSON 的五个顶层字段和二次 JSON 结构已用 Node 实际解析；它只用于格式兼容审计。
4. 当前仓库没有旧源码、数据库、构建产物或测试代码；因此项目是行为重建/新设计，不能称为源码迁移。

## 未知项与处理

| 未知项 | 当前状态 | 处理决定 |
|---|---|---|
| 旧应用源码/数据库/工程文件 | `UNAVAILABLE` | 不猜测旧接口；从 PR-01 起以合同和中性 fixtures 建立新实现。 |
| UI 交互是否真实工作 | `UNVERIFIED` | 截图只作功能/状态参考；行为在对应 PR 的 E2E/可访问性测试中证明。 |
| 用户供应商权限、模型参数是否生效 | `UNVERIFIED` | 建 mock 协议快照；live smoke 需用户授权，200 不等于参数已生效。 |
| Tauri CLI、Android SDK/设备、Xcode/设备 | `BLOCKED_PLATFORM` | 记录每个平台实际 build/run；缺失环境不得声称完成。 |
| API/模型官方字段的时效性 | `UNVERIFIED` | `MODEL_CAPABILITIES_2026-09-30.md` 只做当日基线；实施/发行前重新核验。 |
| 默认 UI、并发、目标字数等产品偏好 | `DESIGN_DEFAULT` | 依 SPEC 的默认值，写入项目配置并在 PR-09/17 允许停止状态修改。 |

## 设计边界

- Rust application services 是 Tauri command 与 Axum HTTP/SSE 的共同入口；浏览器不获得 Tauri IPC。
- 原始文件、source revision、blob 和派生结果采用追加/哈希/快照；改写仅限已批准窗口，窗口外原文保持不变。
- Web 是单用户自托管服务；默认 loopback + 认证；移动端使用 content URI/Files/Keychain/Keystore 语义，不能伪称桌面路径。
- NSFW 原始附件和真实小说不进入仓库、fixture 或 CI；只使用中性内容，不执行旧模板规则。
