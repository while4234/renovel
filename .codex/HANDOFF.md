# Project Handoff

Last updated: 2026-10-07 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: ready for handoff

## Current Goal
优化合并输出为无场景标注的小说阅读器，并在桌面端与移动端提供章节前后导航；同时保持 Android 三个章节操作按钮和对比阅读布局在目标手机尺寸上可用。

## Current Position
实现与双端真实运行验收已完成。合并输出现在标记为阅读视图，会移除场景标注节点，章节正文末尾显示“上一章/下一章”按钮；按钮读取完整章节顺序，支持虚拟列表定位，并在切换后重置正文滚动位置。移动端章节操作区使用三列布局，对比阅读内容占满可用宽度且移除内嵌边框。

## Recent Actions
- 更新 `apps/ui/public/workbench/bridge.js`：合并阅读器标记、标注清理、章节顺序缓存、虚拟列表跳转、边界禁用和滚动复位。
- 更新 `apps/ui/public/workbench/assets/Progress-DLX7DR-T.js` 与 `scripts/patch-legacy-progress.mjs`：为旧版合并阶段提供稳定阅读视图标记。
- 更新 `apps/ui/public/workbench/mobile.css`：三按钮单行排布、44px 触控高度、无边框对比阅读布局和窄屏字号/间距适配。
- 新增 `docs/platform/mobile-adaptation.md`，记录 vivo X90 Pro、iPhone 18 Pro、iPhone 18 Pro Max 的长期移动端适配约束，并从 Android 文档引用。
- 新增 `apps/ui/test/merge-reader.test.mjs`；更新 UI 测试脚本与基线断言。
- 更新 `scripts/patch-android-release.mjs`，打包前同步最新 UI dist 到生成的 Android assets，避免 APK 嵌入旧版 workbench。

## Changed / Relevant Files
- `apps/ui/public/workbench/bridge.js`
- `apps/ui/public/workbench/assets/Progress-DLX7DR-T.js`
- `apps/ui/public/workbench/mobile.css`
- `apps/ui/test/merge-reader.test.mjs`
- `apps/ui/test/ui-baseline.test.mjs`
- `apps/ui/package.json`
- `docs/platform/mobile-adaptation.md`
- `docs/platform/android.md`
- `scripts/patch-legacy-progress.mjs`
- `scripts/patch-android-release.mjs`

## Validation
- `npm.cmd --prefix apps/ui run test:unit` -> 56/56 passed。
- `node --check apps/ui/public/workbench/bridge.js`、`git diff --check` -> passed。
- `npm.cmd run build:ui`、`npm.cmd run build:desktop` -> passed。
- `npm.cmd run build:android:release` -> arm64 Release APK passed；APK v2 签名验证通过。最终 APK 内 `bridge.js`、`Progress-DLX7DR-T.js`、`mobile.css` 与 UI dist 字节一致。
- Android 真实运行验收：`reader=true`、`annotation=false`；首章“上一章”禁用、末章“下一章”禁用；连续点击“下一章”可从第一章到第二章再到第三章。截图：`.codex/android-reader-full-final.png`。
- 桌面真实运行验收：`reader=true`、`annotation=false`，首章/下一章边界状态正确，并通过真实点击完成第一章→第二章→第三章→返回第一章。截图：`.codex/desktop-reader-final-stable.png` 与 `.codex/desktop-reader-footer-final.png`。桌面使用最终构建的已改写章节 fixture，Android 使用 3/3 已改写验收 fixture。

## Blockers / Risks
- 没有本次源码阻塞项。桌面验收 fixture 与 Android fixture 均用于验证阅读器行为，不代表用户项目的所有章节都会自动完成改写。
- `.codex/` 下的运行数据库、模拟 provider、脚本和截图仅用于验收，保持未跟踪；不得提交凭据、数据库、原始小说内容或生成输出。

## Next Steps
- 提交本次源代码、测试、适配契约与交接记录。
- 后续移动端界面修改继续按 `docs/platform/mobile-adaptation.md` 同时检查三个目标尺寸。
