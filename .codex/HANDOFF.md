# Project Handoff

Last updated: 2026-10-25 17:52 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: delivered; implementation pushed to origin/main

## Current Goal
完成插图工作台的场景识别、自动定位、移除和场景标签优化，并用已安装的 Windows 与 Android 构建验收新增界面。

## Current Position
- 场景角色候选的根因是 `list_scenes` 只扫描模型选中的原文窗口，没有扫描同场景 `source.evidence`。现在以原文窗口为主，再把 evidence 中出现且能在同章不可变原文验证的角色补入候选；不会退回项目角色全集。
- 多场景自动定位的根因是多个场景落入同一个合并改写窗口时，旧 endpoint 映射把窗口内部边界当作冲突直接失败。现在按保留文本锚点、段落映射、UTF-8 安全的比例回退依次定位，因此同章相邻或同一段附近的多个场景可以稳定生成插图位置。
- 合并输出移除卡住的根因是 legacy iframe 直接调用 WebView2 的内部 Tauri bridge，调用一直 pending。现在优先调用父工作台 bridge，并保留 15 秒超时和明确错误反馈。
- 场景展示现在携带源章节标题 `chapterTitle` 与模板识别名称 `categoryName`，按源章节重新编号，显示格式为 `第20章 标题 场景1 亲吻场景`；缺少标题或名称时使用兼容回退。

## Recent Actions
- 更新 `crates/domain/src/illustrations.rs`、`crates/application/src/illustrations.rs`、`apps/ui/src/illustrations/types.ts` 与 `apps/ui/src/illustrations/workspace.tsx`。
- 从项目模板设置中的 `categories` 解析模板名称，并加入服务端回归测试和 UI 标签回归测试。
- 更新 legacy bridge、场景定位测试、合并阅读器测试和 `docs/illustration-contract.md`。
- 安装 Windows NSIS 与 Android arm64 APK，打开真实项目完成新增标签界面验收。旧的多场景插入/移除流程不重复执行，沿用已存在的 `.codex/acceptance-image/desktop-illustration-receipt.json` 功能凭据。
- 双端截图与哈希回执：`.codex/acceptance-image/20261025/scene-labels/dual-platform-scene-label-receipt.json`。

## Changed / Relevant Files
- `crates/application/src/illustrations.rs`: 角色证据补全、模板类别名称解析、合并改写窗口 endpoint 映射及回归测试。
- `crates/domain/src/illustrations.rs`: 场景章节标题与模板类别名称字段。
- `apps/ui/src/illustrations/workspace.tsx`: 章节下拉、场景编号和完整展示标签。
- `apps/ui/public/workbench/illustration-hooks.js`: 父 bridge 调用、移除超时与确认。
- `docs/illustration-contract.md`: 场景元数据与定位合同。
- `.codex/acceptance-image/20261025/scene-labels/`: ignored 双端 native 截图和验收回执。

## Validation
- `cargo fmt --all -- --check`: passed.
- `git diff --check`: passed.
- `npm.cmd --prefix apps/ui run typecheck`: passed.
- Targeted UI tests: scene label and scene generation tests 2/2 passed; identified-scene evidence test passed.
- `cargo test -p runtime-core`: 126 unit tests passed; integration release/fault tests passed; one existing ignored migration test.
- Serial `npm.cmd run build:desktop:installer`, `npm.cmd run build:android:release`, and `npm.cmd run release:check`: passed.
- Desktop installed acceptance: source chapter headings plus template scene names rendered at CSS viewports 768×1024, 960×640, 1024×768, 1280×800, 1440×900.
- Android installed acceptance: package `com.while4234.renovel` on `emulator-5554`; source chapter headings plus template scene names rendered at 320×740, 390×844, 402×874, 440×956 and 844×390 landscape. Native screenshots record DPR 1 and a 24px top safe-area inset. Android behavior remains layout acceptance only per project rules.

## Artifacts
- Windows EXE SHA-256: `298673af50ad448c994210eee45f568d8a0f7e1403467afd7875128a4d6835cd`.
- Windows MSI SHA-256: `8bfa44dbcfd1fd61004df044d1afa457f431d51c87d71f4eb6c72bfb77d1ca65`.
- Windows NSIS SHA-256: `6ce8788f26c5ad1f8b8252d277d38093135c33edc9570b818cc1ed39466201f8`.
- Android arm64 APK SHA-256: `b4a486d19dbb880cb06a5971b2e7068f15d6eb339a781f98497ff31a08a0d1dc`.

## Blockers / Risks
- A configured category rule with no human-readable name keeps the category suffix absent; source chapter/title and scene number still render.
- Existing unrelated compiler warnings remain unchanged.

## Delivery
Implementation commit `11e2a0a` was pushed to `origin/main` without force-push. Post-commit `npm.cmd run release:check -- --strict` passed with a clean worktree. The follow-up handoff/Git-note commit records this delivery state.
