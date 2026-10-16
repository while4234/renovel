# Project Handoff

Last updated: 2026-10-17 03:08 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
修复自动/半自动改写事件的实时状态、共享并发调度与失败恢复，并在最终桌面端和 Android arm64 包上用真实三并发工程验收后提交推送。

## Current Position
源码与最终发布包已完成。场景任务在共享 provider 槽位真正获准后才发出 `（进行中）`；排队任务保留 `（排队中）`，同一章节场景可并行，后续章节受章节闸门约束，失败重试可复用成功结果。事件面板遗漏进行中后缀的最终根因是 legacy iframe 的 Vue active-task 行键只包含任务身份，不包含 `status`；同一任务从 queued 变为 running 时 DOM 节点被复用，内存状态已更新但用户仍看到旧的排队文本。现在行键包含状态，并保留先监听后读取、同任务状态单调合并和快速 provider 的可见 running 帧。

模拟器模型“无返回”的真实根因是 Android 模型记录/credentialRef 存在但 Android Keystore 中没有密钥（重装或同步后会出现），请求会得到 credential 未配置而非模型响应。通过应用更新模型流程补齐密钥后 `test_ai_connection` 成功，三并发生成成功；该操作没有把密钥写入仓库或交接文件。

## Recent Actions
- 完成共享 provider 池、优先级、章节顺序闸门、重试复用、最多三个排队事件和事件清理的 UI/legacy bundle 修复。
- 重新构建 UI、Windows EXE/MSI/NSIS 和 Android arm64 Release APK，并安装最终 APK 到 `emulator-5554`。
- 桌面真实工程 `555edeb8-115e-4e79-ba81-ed777c65446a`：`concurrency=3`，同一事件帧出现三个场景改写 running，随后进入 stage 5，`start={success:true,data:true}`。
- Android 真实工程 `9480de84-d199-47a0-8131-c2810bd6b25e`：`concurrency=3`，采样 224 个场景事件，31 个三 running 样本，`maxConcurrentRunning=3`，最终章节质量通过且无失败。
- 更新长期开发记忆：模型密钥预检/Keystore hydration、mock ping 请求分类、PowerShell/构建进程与验收脚本的可复现注意事项。
- 更新长期开发记忆：legacy 进度行必须按“任务身份 + 状态”重新渲染，真实验收必须同时检查 Pinia、原始事件和 iframe DOM。

## Changed / Relevant Files
- `apps/ui/src/workbench-bridge.ts`: 共享槽位状态、排队/运行事件、重试缓存与调度。
- `scripts/patch-legacy-progress.mjs`: legacy listener 先注册、单飞初始化和 running 状态单调保护。
- `apps/ui/public/workbench/assets/`: 与源码同步的 legacy bundle 修补。
- `apps/ui/src/workbench-frontend.tsx`, `apps/ui/public/workbench/index.html`: native iframe cache bust。
- `apps/native/src-tauri/android/release/res/xml/renovel_network_security_config.xml`: Android 本地 provider HTTP 访问策略。
- `apps/ui/test/workbench.test.mjs`, `apps/ui/test/workbench-execution.test.mjs`, `apps/ui/test/android-release-config.test.mjs`: 回归覆盖。
- `apps/ui/public/workbench/assets/Progress-DLX7DR-T.js`: active-task key 增加状态，修复 queued -> running DOM 复用。

## Validation
- `npm run test:unit` -> Rust workspace tests全部通过；UI 137/137通过（首次旧断言失败已同步改为状态感知断言后重跑通过）。
- `npm run test:contracts` -> passed。
- `npm run build:ui` -> passed。
- `npm run build:desktop:installer` -> EXE/MSI/NSIS passed。
- `npm run build:android:release` -> arm64 APK passed；apksigner v2 passed；APK内嵌 UI bundle 与 `apps/ui/dist` 字节一致且含 `pipeline-scene-status`。
- `npm run lint:rust` -> baseline failure only: untouched `crates/storage/src/lib.rs:2574` has cargo fmt closure formatting diff; no storage source was changed for this task。
- Final APK: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`, SHA-256 `2B11E0B7A770D0376D4138DB9A22D807B8C41F1AC6A80FA61F83AEAC51B50387`。
- Final desktop: EXE `94500B4411E2C1DE76FF76E7F112B9E5D7A0237582A098399BFC8543D9986569`; MSI `69389B418E705D7E93F1CED8B6F45901E0CD9636F28E62843E9C20846BFC0BA4`; NSIS `80BAEA7E4D380AD8BAA01762E03E5A80316D09A630EE05ACDCA701AFBC415C10`。
- Android DOM acceptance: project `9480de84-d199-47a0-8131-c2810bd6b25e`, concurrency 3, 23 samples with all three scene rows visible as `（进行中）`, then all three `（成功）`, no queued scene row during admission. Desktop DOM acceptance: project `555edeb8-115e-4e79-ba81-ed777c65446a`, concurrency 3, 23 samples with all three scene rows visible as `（进行中）`, then terminal success.

## Blockers / Risks
- `cargo fmt --check` 的既有 storage 格式差异未纳入本次提交；功能测试、构建和双端真实验收通过。
- 本地 `.codex/` 只保存验收脚本/结果，不应提交；其中可能包含运行数据库、日志或测试密钥路径。

## Next Steps
1. Commit and push the status-aware legacy row-key fix.
2. 后续真实 Android 验收先确认模型密钥已在 Keystore 中，再开始 provider-backed 工程。

## Commit
`e0648c5` (`fix: rerender rewrite task status transitions`), pushed to `origin/main`.

## Notes For Next Session
- 真实 running 断言必须读取 iframe `pipeline-progress` 原始事件；只看最终 workspace 会错过中间态。
- 模拟器启动后 native API 可能晚于 WebView 首屏可用；验收脚本应等待项目列表完成后再创建/启动工程。

