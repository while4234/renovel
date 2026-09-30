# PR-00 技能与工具链审计

审计命令均在 Windows PowerShell 5.1.18362.145 执行。以下“可用”只表示命令/文件真实存在，不代表后续产品验收已通过。

## 技能路径

| 技能 | 实际路径 | 状态 | 用途 |
|---|---|---|---|
| pr-pipeline-orchestrator | `C:\Users\Hi\.codex\skills\pr-pipeline-orchestrator\SKILL.md` | AVAILABLE | PR-00–24 串行编排；其 references、schema、脚本和测试均存在。 |
| project-git-keeper | `C:\Users\Hi\.codex\skills\project-git-keeper\SKILL.md` | AVAILABLE | Git 安全、提交、回滚与秘密排除。 |
| project-handoff | `C:\Users\Hi\.codex\skills\project-handoff\SKILL.md` | AVAILABLE | `.codex/HANDOFF.md` 维护。 |
| self-evolution-memory | `C:\Users\Hi\.codex\skills\self-evolution-memory\SKILL.md` | AVAILABLE | 工具链错误记忆；本机 `py` 不存在，脚本未运行。 |
| check-work | `C:\Users\Hi\.codex\skills\check-work\SKILL.md` | AVAILABLE | 可在后续请求明确要求核验时使用。 |
| Tauri/Rust、Axum、SQLite、React/Tailwind 专用 skill | 配置 skill 根未发现对应目录 | `BLOCKED_SKILL`（非 PR-00 代码阻塞） | 后续依赖官方文档和真实编译工具链，不虚构命令。 |

## 工具命令实测

| 工具 | 实际结果 |
|---|---|
| Git | `git version 2.53.0.windows.1` |
| GitHub CLI | `gh version 2.100.0 (2026-09-03)`；已登录 `while4234`，`repo` scope；令牌内容未记录。 |
| Rust（PATH） | `rustc`、`cargo`、`rustup` 均 `MISSING`。 |
| Rust（绝对路径） | `C:\Users\Hi\.cargo\bin\rustc.exe` → `rustc 1.97.1`；cargo → `1.97.1`；rustup → `1.29.0`；active toolchain `stable-x86_64-pc-windows-msvc`。 |
| Node/npm/pnpm | Node `v24.19.0`；`npm.cmd` `11.17.0`；`pnpm.cmd` `10.12.4`。PowerShell 的 `npm`/`pnpm` shim 版本调用不可直接作为验证命令，后续统一使用 `.cmd`。 |
| Python | 只有 `C:\Users\Hi\AppData\Local\Microsoft\WindowsApps\python.exe` 商店别名；`py` 缺失，未运行 Python 校验。 |
| Tauri CLI | `MISSING`。 |
| Android | `adb` `MISSING`；Android SDK/模拟器未验证。 |
| Apple | `xcodebuild` `MISSING`；当前 Windows 环境无 Xcode/macOS。 |
| 其他 | `bun`、`dotnet`、`java`、`gradle` 均 `MISSING`。 |

缺少命令或设备的后续 PR 必须使用 `BLOCKED`/`UNVERIFIED`，不得把文档描述写成构建通过。Rust 可用绝对路径，但 PR-01 应明确锁定 PATH/toolchain 方案并提交真实版本输出。

## 网络、模型与设备

本 PR 未调用任何付费模型、供应商 API 或外部设备。API key、真实小说和原始附件均未进入仓库。后续联网测试默认 mock；live API、签名、真机和 Apple 工具需要单独授权/环境证据。
