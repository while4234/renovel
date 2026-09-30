# PR-00 报告：仓库、技能与需求审计

状态：`completed`
分支：`main`
范围：只提交合同镜像、审计、ADR、需求追踪和本报告；不实现业务代码，不 push。

## 变更

- 将用户合同的 50 个“内嵌文件”保存到 `docs/rebuild-plan/`，包括 PR-00–24、81 条验收、schema 和中性 fixtures。
- 新增 `docs/audit/`：仓库基线、来源/附件界限、技能与工具链审计、材料清单、81 条需求追踪和自查记录。
- 新增 `docs/adr/0001`–`0007`：共享核心/宿主、不可变修订、文本坐标与计数、Web/移动边界、模型能力证据、旧模板隔离、串行 PR 证据门槛。
- 更新 `.codex/HANDOFF.md` 为 PR-00 完成和 PR-01 前置状态。
- 更新 `GIT_HISTORY.md`，记录本次文档提交和验证/回滚信息。
- 原始 `UI.zip`、旧 JSON、真实小说、API key 和运行时 `.codex/pr-pipeline/` 均未进入提交。

## 实际验证

以下命令在本机实际执行，退出码均为 `0`，除明确标注外没有把未执行项目记为 PASS：

| 命令/检查 | 实际结果 |
|---|---|
| `git status --short --branch`、`git log -1 --format='%H %s'`、`git remote -v` | `main` 基线为 `ed087214e9b9c32a229e0239feec3f6c914d7ef5`，远程为 `github`；审计前只有 `docs/` 未跟踪。 |
| `gh auth status --hostname github.com` | 已登录 `while4234`，`repo` scope；令牌未记录。 |
| `gh repo view while4234/renovel --json name,owner,isPrivate,defaultBranchRef,url` | 私有仓库，默认分支 `main`，URL 与 remote 一致。 |
| `Get-FileHash`（合同、UI.zip、旧 JSON） | 合同 `6665C92C…B513CBC4D`；UI `cfe1e83e…1c44e9bdd6`；JSON `ee9d34c1…be33f5f4a`；完整值见 `docs/audit/PR-00-MATERIALS.md`。 |
| `tar -tf C:\Users\Hi\Desktop\UI.zip` | 26 条目：目录 + 25 张 PNG，文件名 `UI/1.png`–`UI/25.png`。 |
| Node `JSON.parse` 旧 JSON（二次解析两个字段） | 顶层 5 字段；`categoryPrompts` 13 项；`categories` 13 项。 |
| `Get-ChildItem docs/rebuild-plan -Recurse -File` | 50 个合同镜像文件。 |
| 绝对路径 Rust 版本 | rustc/cargo `1.97.1`，rustup `1.29.0`，MSVC stable toolchain。 |
| `node --version`、`npm.cmd --version`、`pnpm.cmd --version` | Node `v24.19.0`、npm `11.17.0`、pnpm `10.12.4`。 |
| Node 解析 `.codex/pr-pipeline/manifest.json` 并检查 `version=2`、`pr_count=25`、ID 连续 | 生成包为 v2，25 个 PR，当前 PR 顺序正确。 |
| `git diff --check`、`git diff --cached --check` | 文档无 Git 空白错误。 |

## 未执行、阻塞和风险

| 项目 | 状态 | 原因/后续 |
|---|---|---|
| Python `pr_pipeline.py` 命令及其单元测试 | `NOT RUN` / `UNVERIFIED` | PATH 中只有 Microsoft Store `python.exe` 别名，`py` 缺失；生成包已由现有 manifest 提供，PR-01 应在可用 Python 后重新验证。 |
| Tauri CLI、业务编译、Rust fmt/clippy/test、UI lint/typecheck/build | `NOT RUN` | 本 PR 明确不创建业务代码；PR-01 建立真实脚本后执行。 |
| Android SDK/ADB/模拟器 | `BLOCKED_PLATFORM` | 本机命令缺失；PR-21 分开记录。 |
| Xcode/iOS 模拟器/真机/签名 | `BLOCKED_PLATFORM` | 当前 Windows，无 Xcode/macOS；PR-22 分开记录。 |
| 真实 OpenAI/Anthropic/其他模型请求 | `NOT RUN` | 无授权、无 API key，默认使用 mock。 |
| 旧应用源码/数据库行为兼容 | `UNAVAILABLE` | 用户未提供；按新设计重建，不能声称源码迁移。 |
| 专门 Tauri/Rust/Axum/SQLite/React skill | `BLOCKED_SKILL` | 配置 skill 根无对应目录；使用通用 pipeline/Git/handoff skill 和官方来源，后续 PR 继续显式标记。 |

## 迁移与回滚

本 PR 没有数据库或产品数据迁移。合同镜像是追加材料；旧 JSON 仍在外部原路径，未复制。回滚为 `git revert <本 PR commit>`，只撤销文档和合同镜像；不会删除外部附件、用户工作区或运行时 pipeline 文件。

## 审查结果

- 范围审查：`PASS`，没有业务代码、旧附件或秘密被 stage。
- 来源审查：`PASS`，源码证据、截图事实、JSON 结构、公开来源和新设计分开。
- 完整性审查：`PASS`，50 个材料文件、81 个验收 ID、PR-00–24 连续路线均有追踪。
- 真实性审查：`PASS`，缺失工具/设备/API 只写 `NOT RUN`、`UNVERIFIED` 或 `BLOCKED_PLATFORM`，没有虚构测试结果。
- 残余风险：Python/Tauri/移动工具链未验证；模型官方页面和网关能力需要实现/发行前重新核验。

## 下一 PR

PR-01 在本提交之上建立 Rust workspace、React/Vite UI、Tauri/Axum 双宿主和真实根测试脚本；先解决 Rust PATH、Python/流水线验证和 Tauri CLI 状态，再执行真实 fmt/clippy/test/typecheck/build。PR-01 不得把本报告中的平台阻塞改写为通过。
