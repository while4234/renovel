# Project Handoff

Last updated: 2026-10-07 08:55 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: done

## Current Goal

修复 Android 竖屏工作台的场景批注遮挡、进度阶段文字重叠和内容对比窄列问题，并重新打包 arm64 Release APK。

## Current Position

Android 竖屏现在让场景批注保持正常文档流且使用不透明背景；内容对比隐藏原文列、把改写列铺满并缩小正文；进度阶段轨道使用更高的移动端布局和可换行标签。最终 Release APK 已构建、签名、安装并启动验收。

## Recent Actions

- 在 legacy workbench bridge 中标记批注父容器，章节切换时清理旧批注面板。
- 在 `mobile.css` 中加入 Android 竖屏阶段网格、批注流式布局和改写列全宽规则，并更新资源缓存版本。
- 在 legacy Progress CSS patcher 中加入幂等的移动端阶段头部/轨道保护规则。
- 增加 UI 回归断言，覆盖批注、改写列、阶段轨道和 patch 幂等性。
- 用最终 `apps/ui/dist/workbench` 覆盖生成 Android 资源后执行 `assembleArm64Release -x :app:rustBuildArm64Release`。

## Changed / Relevant Files

- `apps/ui/public/workbench/mobile.css`: Android 竖屏布局、批注流、改写列和阶段轨道规则。
- `apps/ui/public/workbench/bridge.js`: 批注父容器标记、旧面板清理和面板标识。
- `apps/ui/public/workbench/assets/Progress-BU3DqSiX.css`: 幂等 patch 写入的移动端阶段保护规则。
- `scripts/patch-legacy-progress.mjs`: 每次 UI 构建重现 Progress CSS 移动端 patch。
- `apps/ui/public/workbench/index.html`: 更新 bridge、sync 和 mobile CSS cache query。
- `apps/ui/test/ui-baseline.test.mjs`: Android 竖屏回归断言。

## Validation

- `npm.cmd --prefix apps/ui run test:unit` -> 48 passed。
- `npm.cmd run typecheck` -> passed。
- `npm.cmd run test:contracts` -> passed。
- `node --check apps/ui/public/workbench/bridge.js` -> passed。
- `npm.cmd run build:ui` -> passed。
- `assembleArm64Release -x :app:rustBuildArm64Release` -> passed。
- APK asset hash comparison against `apps/ui/dist/workbench` -> passed for index, bridge, mobile CSS and Progress CSS。
- `apksigner verify --verbose` -> v2 signature passed。
- `adb install -r -d` and Android emulator launch smoke test -> passed; project page rendered after WebView startup.
- `npm.cmd run lint:rust` -> not clean because pre-existing uncommitted `apps/native/src-tauri/src/host.rs` needs rustfmt; unrelated to this UI change。

## Blockers / Risks

- APK uses the project-local Android debug keystore for internal validation; production distribution needs the official release keystore.
- Existing unrelated working-tree changes and `.codex/` runtime artifacts remain unstaged.

## Next Steps

1. Review the scoped UI diff and local commit.
2. For store distribution, replace the internal signing key and run the release build with the production keystore.

## Notes For Next Session

- Generated Android assets under `apps/native/src-tauri/gen/android/app/src/main/assets/workbench` are build output; copy from `apps/ui/dist/workbench` before direct Gradle assembly when bypassing the Rust Gradle task.
- Keep unrelated existing changes out of the UI fix commit.