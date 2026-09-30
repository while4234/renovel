# PR-01 报告：共享工作区与双宿主骨架

状态：`completed`
分支：`main`
范围：建立共享 Rust DTO/use-case、Axum Web 宿主、Tauri thin host、Vite/TypeScript SPA、真实根脚本和 CI。未加入业务数据、数据库、模型调用或移动 sidecar。

## 变更

- 新增 Rust workspace：`runtime-contracts`、`runtime-core`、`renovel-server` 和 `renovel-native`。
- `runtime-contracts` 定义 `RuntimePort`、`HealthResponse`、`RuntimeResponse` 和 `HostKind`；`runtime-core::RuntimeService` 是两类宿主共同调用的 use case。
- Axum 只监听 loopback，提供 `/api/health` 和 `/api/runtime`；路由测试直接调用共享 `RuntimeService`。
- Tauri 2 thin host 注册同一 use case 的 `health`/`runtime` commands，权限仅保留 `core:default`。
- 新增共享 `packages/contracts` DTO schema 和可重复生成/漂移检查；SPA 通过 Web `/api/runtime` 读取运行时状态，不假设浏览器拥有 Tauri IPC。
- 新增根 `lint`、`typecheck`、`test:unit`、`test:contracts`、`test:e2e`、`build` 脚本、锁定的 Rust/Node 版本、`Cargo.lock`、`package-lock.json` 和 CI 工作流。

## 实际验证

| 命令 | 结果 | 证据/说明 |
|---|---|---|
| `C:\Users\Hi\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\cargo.exe fmt --all -- --check` | `PASS` | 退出码 0；stable 本地工具链实际版本为 rustc/cargo 1.97.1。 |
| `...cargo.exe metadata --no-deps --format-version 1` | `PASS` | workspace、四个 crate 和依赖图可解析，退出码 0。 |
| `npm.cmd ci --ignore-scripts --offline --fetch-retries=0` | `PASS` | lockfile 可在本地缓存复现安装，退出码 0。 |
| `npm.cmd run lint` | `PASS` | Rust fmt、UI TypeScript 检查、DTO 生成漂移检查均执行，退出码 0。 |
| `npm.cmd run test:contracts` | `PASS` | schema 与生成的 TypeScript DTO 一致，退出码 0。 |
| `npm.cmd run typecheck` | `PASS` | Vite/React TypeScript 检查，退出码 0。 |
| `npm.cmd --prefix apps/ui run test:unit` | `PASS` | Node contract smoke test 1/1 通过，退出码 0。 |
| `npm.cmd --prefix apps/ui run build` | `PASS` | Vite 6.3.5 生产构建成功，退出码 0；产物在忽略的 `apps/ui/dist`。 |
| `npm.cmd run test:unit`（x64 MSVC Developer Command Prompt） | `PASS` | Rust workspace tests 6 个通过，所有 doctest 通过；UI contract smoke 1/1 通过，退出码 0。 |
| `C:\...cargo.exe clippy --workspace --all-targets -- -D warnings`（x64 MSVC） | `PASS` | 退出码 0，无 warning。 |
| `npm.cmd run build`（x64 MSVC Developer Command Prompt） | `PASS` | `renovel-server` Rust build 和 Vite production build 均成功，退出码 0。 |
| `npm.cmd run test:e2e`（x64 MSVC Developer Command Prompt） | `PASS` | 脚本启动 loopback server、请求 `/api/health`、校验 DTO 后清理进程，退出码 0。 |
| `cargo.exe build -p renovel-native`（x64 MSVC Developer Command Prompt） | `PASS` | Tauri native executable 编译成功，退出码 0；加入最小合法 `icons/icon.ico` 以满足 tauri-build 资源要求。 |
| `cargo tauri --version` | `UNVERIFIED` | Cargo subcommand 未安装；Tauri host 已通过直接 Cargo build/test 验证，CLI 打包仍留待后续发行 PR。 |
| Android SDK/ADB、Xcode/iOS | `BLOCKED_PLATFORM` | PR-01 不执行移动交叉构建；PR-00 已记录缺失工具链，后续 PR 单独验证。 |

## 审查结果

- `PASS`：Web 路由和 Tauri commands 均只调用 `RuntimeService`，DTO 字段使用同一 Rust/TypeScript 契约。
- `PASS`：Web 绑定强制 `SocketAddr::is_loopback()`；默认值为 `127.0.0.1:4317`，没有公开监听开关。
- `PASS`：没有业务假数据、API key、真实小说或原始附件进入代码/fixture。
- `PASS`：根脚本执行真实检查；没有“打印通过”的占位测试。
- `PASS`：x64 MSVC Developer Command Prompt 提供 linker 后，Rust 编译、clippy、workspace unit/doc tests、Web e2e 和 Tauri native build 全部通过。
- `UNVERIFIED`：没有安装 `cargo-tauri` subcommand，因此未执行 CLI dev/bundle；这不影响直接 Cargo native host build 证据。

## 迁移、回滚与风险

- 迁移：无数据库或用户数据迁移；仅新增 workspace、前端包锁和运行时配置。
- 回滚：删除本 PR 新增目录/配置，或使用 `git revert <PR-01 commit>`；不触碰 PR-00 合同镜像、外部附件或用户数据。
- 风险：当前 CI 的 `ubuntu-latest` 可运行 Rust/Node 检查，但 Windows Tauri build 仍需带 WebView2/MSVC 的平台 job；本机验证使用 stable 目录中的 1.97.1 工具链，并在报告中保留该事实。
- 依赖：发行 PR 需要单独安装/验证 `cargo-tauri` CLI、签名和打包工具；本 PR 不伪造 CLI 打包完成。

## 下一步

PR-01 验证已完成；创建唯一的 scoped commit 后交由主代理验证并进入 PR-02。移动平台仍按 PR-00 状态分别记录，不在本 PR 宣称支持。
