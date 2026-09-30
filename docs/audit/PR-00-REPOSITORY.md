# PR-00 仓库与执行基线审计

审计时间：2026-09-30（Asia/Shanghai）
仓库：`D:\renovel`
基线提交：`ed087214e9b9c32a229e0239feec3f6c914d7ef5` (`chore: initialize repository history`)
当前分支：`main`，跟踪 `github/main`

## 真实仓库状态

审计开始时的命令与结果：

| 命令 | 结果 |
|---|---|
| `git status --short --branch` | `## main...github/main`；`docs/` 为未跟踪目录；没有已修改跟踪文件。 |
| `git log -1 --format='%H %s'` | `ed087214e9b9c32a229e0239feec3f6c914d7ef5 chore: initialize repository history` |
| `git remote -v` | `github https://github.com/while4234/renovel.git`（fetch/push）。 |
| `git ls-files` | 只有 `.gitignore`、`GIT_HISTORY.md`、`.codex/HANDOFF.md`；没有业务源码。 |
| `git status --short --ignored` | `.codex/pr-pipeline/` 被 `.gitignore` 忽略；运行时包没有进入提交。 |

`docs/rebuild-plan/` 是用户合同的 50 个内嵌文件镜像，已在本 PR 纳入有意变更；未把该目录误判为旧应用源码。

## 指令与技能

- 仓库内没有发现 `AGENTS.md`（递归 `Get-ChildItem -Filter AGENTS.md` 返回空）；本次适用的仓库规则来自用户提供的合同和根目录技能。
- 已读取并按适用范围执行：
  - [`pr-pipeline-orchestrator`](C:/Users/Hi/.codex/skills/pr-pipeline-orchestrator/SKILL.md)：串行、每 PR 一个持久子代理、当前 PR 完成后才推进；子代理本 PR 只提交本地，不 push。
  - [`project-git-keeper`](C:/Users/Hi/.codex/skills/project-git-keeper/SKILL.md)：安全忽略规则、只提交有意文件、提交前检查 staged diff。
  - [`project-handoff`](C:/Users/Hi/.codex/skills/project-handoff/SKILL.md)：任务结束更新 `.codex/HANDOFF.md`，不写入秘密。
  - [`self-evolution-memory`](C:/Users/Hi/.codex/skills/self-evolution-memory/SKILL.md)：记录可复用的工具链/命令错误；当前环境没有可用 `py` 解释器，因此未运行其 Python 脚本。
- `pr-pipeline-orchestrator` 正文引用的 `references/`、`resources/schemas/`、`scripts/pr_pipeline.py` 和测试文件均存在；实际渲染包位于被忽略的 `.codex/pr-pipeline/`。
- 未发现专门的 Tauri/Rust、Axum、SQLite、React/Tailwind 或移动平台 skill：按合同的标记约定记为 `BLOCKED_SKILL`（不阻塞本审计文档；未来实现必须使用官方文档和实际工具链，并在相应 PR 报告中复核）。

## 源码、存储与构建盘点

仓库中没有 `Cargo.toml`、`package.json`、`tauri.conf.*`、`src/`、`crates/`、`apps/`、数据库文件、迁移目录、构建产物或测试目录。合同描述的 Rust workspace、React/Vite UI、SQLite 数据层和两类宿主全部属于待实现新设计，不是旧源码迁移。

旧应用源码、旧数据库和旧工程文件均未提供，因此无法证明旧实现的接口、持久化格式或行为。不得把 `UI.zip` 截图或旧 JSON 当作这些证据。

## GitHub 与权限状态

`gh auth status --hostname github.com` 实际显示账号 `while4234` 已登录（`repo` scope）；`gh repo view while4234/renovel --json ...` 显示仓库为私有、默认分支 `main`。本 PR 遵守提示边界，不 push、不创建额外远程写入；远程已存在且与本地基线一致。

## 保护与回滚

- 原始附件保持在仓库外：`C:\Users\Hi\Desktop\UI.zip`、`D:\fleshout\FleshOut\模版\通用NSFW.json`；没有复制、解压或提交。
- 中性 schema/fixtures 只来自 `docs/rebuild-plan/` 镜像，供后续自动化测试使用。
- 本 PR 只增加审计/ADR/追踪文档和合同镜像。回滚方式为 `git revert <PR-00 commit>`；不会删除用户外部附件，也不会触碰业务数据。
