# Project Handoff

Last updated: 2026-10-17 02:12 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
修复自动/半自动改写事件的实时状态、共享并发调度与失败恢复，并在最终桌面端和 Android arm64 包上用真实三并发工程验收后提交推送。

## Current Position
源码与最终发布包已完成。场景任务在共享 provider 槽位真正获准后才发出 `（进行中）`；排队任务保留 `（排队中）`，同一章节场景可并行，后续章节受章节闸门约束，失败重试可复用成功结果。初始 Android 事件漏显示的根因是 legacy iframe 在首次 workspace 读取之后才注册进度监听，且晚到的 queued 帧会覆盖已 running 状态；现已改为监听单飞、先监听后读取、同任务状态单调合并，并为极快 provider 响应保留可见 running 帧。

模拟器模型“无返回”的真实根因是 Android 模型记录/credentialRef 存在但 Android Keystore 中没有密钥（重装或同步后会出现），请求会得到 credential 未配置而非模型响应。通过应用更新模型流程补齐密钥后 `test_ai_connection` 成功，三并发生成成功；该操作没有把密钥写入仓库或交接文件。

## Recent Actions
- 完成共享 provider 池、优先级、章节顺序闸门、重试复用、最多三个排队事件和事件清理的 UI/legacy bundle 修复。
- 重新构建 UI、Windows EXE/MSI/NSIS 和 Android arm64 Release APK，并安装最终 APK 到 `emulator-5554`。
- 桌面真实工程 `555edeb8-115e-4e79-ba81-ed777c65446a`：`concurrency=3`，同一事件帧出现三个场景改写 running，随后进入 stage 5，`start={success:true,data:true}`。
- Android 真实工程 `9480de84-d199-47a0-8131-c2810bd6b25e`：`concurrency=3`，采样 224 个场景事件，31 个三 running 样本，`maxConcurrentRunning=3`，最终章节质量通过且无失败。
- 更新长期开发记忆：模型密钥预检/Keystore hydration、mock ping 请求分类、PowerShell/构建进程与验收脚本的可复现注意事项。

## Changed / Relevant Files
- `apps/ui/src/workbench-bridge.ts`: 共享槽位状态、排队/运行事件、重试缓存与调度。
- `scripts/patch-legacy-progress.mjs`: legacy listener 先注册、单飞初始化和 running 状态单调保护。
- `apps/ui/public/workbench/assets/`: 与源码同步的 legacy bundle 修补。
- `apps/ui/src/workbench-frontend.tsx`, `apps/ui/public/workbench/index.html`: native iframe cache bust。
- `apps/native/src-tauri/android/release/res/xml/renovel_network_security_config.xml`: Android 本地 provider HTTP 访问策略。
- `apps/ui/test/workbench.test.mjs`, `apps/ui/test/workbench-execution.test.mjs`, `apps/ui/test/android-release-config.test.mjs`: 回归覆盖。

## Validation
- `npm run test:unit` -> Rust workspace tests全部通过；UI 137/137通过。
- `npm run test:contracts` -> passed。
- `npm run build:ui` -> passed。
- `npm run build:desktop:installer` -> EXE/MSI/NSIS passed。
- `npm run build:android:release` -> arm64 APK passed；apksigner v2 passed；APK内嵌 UI bundle 与 `apps/ui/dist` 字节一致且含 `pipeline-scene-status`。
- `npm run lint:rust` -> baseline failure only: untouched `crates/storage/src/lib.rs:2574` has cargo fmt closure formatting diff; no storage source was changed for this task。
- Final APK: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`, SHA-256 `8BBBE04523A71D972B0C4E3F3BF5BFCE6468F49E07B40AB132F0A1531D91BC3F`。
- Final desktop: EXE `08A81922C0E5BC8C7D8718E155F1DA1E4D60CA2E837DA1DF5619BF59EFE959CD`; MSI `1A467D377FF749F6291DC52B01E9B9C5FCB27DE46AF5C4FF375022A2FB91B739`; NSIS `14DB0F9DBC0A13A28F061512ACC1718AA2131A26BA310951634E7042A337DD91`。

## Blockers / Risks
- `cargo fmt --check` 的既有 storage 格式差异未纳入本次提交；功能测试、构建和双端真实验收通过。
- 本地 `.codex/` 只保存验收脚本/结果，不应提交；其中可能包含运行数据库、日志或测试密钥路径。

## Next Steps
1. Push the current `main` commit to `origin/main`.
2. 后续真实 Android 验收先确认模型密钥已在 Keystore 中，再开始 provider-backed 工程。

## Commit
`db3cbc0` (`fix: keep rewrite progress live across native routes`)

## Notes For Next Session
- 真实 running 断言必须读取 iframe `pipeline-progress` 原始事件；只看最终 workspace 会错过中间态。
- 模拟器启动后 native API 可能晚于 WebView 首屏可用；验收脚本应等待项目列表完成后再创建/启动工程。

