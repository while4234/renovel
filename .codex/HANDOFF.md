# Project Handoff

Last updated: 2026-10-24 00:12 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal

确认项目要求的安卓和桌面分辨率是否自适应，尤其是用户原图自定义皮肤在不同尺寸下的导航、壁纸连续性与控件可用性。

## Current Position

Android 五档要求尺寸均已用最终安装的 arm64 Release APK 和用户保存的原图检查，设置与项目页无横向溢出或控件出屏。桌面检查发现并修复 901–1099 CSS px 的侧栏覆盖正文问题；Windows 新安装版已在约 1024×768 的窗口中复核。

## Recent Actions

- Android API 37 模拟器检查 320×740、390×844、402×874、440×956、844×390 的项目与设置页，另验证横屏设置可滚动；模拟器已复原 390×844。
- 浏览器检查 768×1024、1024×768、1280×800、1440×900，并扫过 900–1280 CSS px 的导航布局。
- 修复 901–1099 CSS px 侧栏定位，刷新 Workbench 入口和样式版本至 `20261024a`。
- 串行构建并安装 Android APK 与 Windows NSIS；安装版均复核受影响界面。

## Changed / Relevant Files

- `apps/ui/public/workbench/mobile.css`: 中等桌面宽度保留 48 px 导航空间。
- `apps/ui/public/workbench/index.html`, `apps/ui/src/workbench-entry.ts`, `apps/ui/test/skin.test.mjs`: 刷新入口与样式版本及断言。
- `docs/skin-acceptance.md`, `GIT_NOTES.md`: 尺寸矩阵、安装版与产物验收记录。
- `docs/platform/mobile-adaptation.md`: 项目移动端尺寸要求。

## Validation

- `npm run lint` -> 通过；`npm --prefix apps/ui run test:unit` -> 175/175 通过；`git diff --check` -> 通过。
- `npm run build:android:release` -> 通过；APK v2 签名验证、覆盖安装、已安装包回读 SHA-256 一致。最终 APK SHA-256 `DCD5874EED913A826661CF1446ACA0E878680E580746DF9F9859976BD765C0B0`。
- `npm run build:desktop:installer` -> 通过；NSIS 安装退出码 0，安装版项目和设置页导航与内容并排。NSIS SHA-256 `08F154018E623C18B9BDFAC5F92E397F5D307C6A53A5C5697FA2CDAD8BB1236F`。
- 证据截图、测量 JSON、调试脚本与安装包均在本机 `.codex/` 或构建目录，已忽略且不提交 Git。

## Blockers / Risks

- 没有连接物理 Android 手机；安卓结论来自 API 37 模拟器。
- GitHub Actions 状态需要推送后在有权限的环境复核；本机门禁检查通过。

## Next Steps

1. 后续改动在 Android 和 Windows 安装版分别复测受影响流程；两端构建串行，避免共用的 `apps/ui/dist` 被清理。
2. 若连接物理 Android 手机，沿 `docs/skin-acceptance.md` 尺寸矩阵复核真实设备的系统栏与导航。

## Notes For Next Session

- 当前用户原图皮肤名为 `renovel_glass_nav_test_20261023`；壁纸只由宿主绘制，Workbench iframe 透明。
- 截图位于 `.codex/responsive-*.png`，只作本机证据，不要提交测试产物。

## Disk cleanup checkpoint — 2026-10-24 22:51 Asia/Shanghai

- User approved removing regenerable files. Reviewed 14 ignored targets; scoped old Android staging cleanup to app/build because jniLibs contains shared links.
- Status: blocked by automatic approval. Both guarded batch deletion and one explicit old heap-dump deletion were rejected with only "blocked by policy". Neither command started; no files deleted and all 14 targets remain.
- Before documentation edits, all 298 tracked-file SHA-256 values matched the preflight. Source, databases, backups, toolchains, snapshots, latest releases and existing test binaries remain intact.
- Scope and verification: docs/maintenance/disk-cleanup-2026-10-24.md; ignored receipt: .codex/disk-cleanup-20261024/receipt.json.
- Existing illustration objective and acceptance gaps above remain active. Do not bypass the deletion rejection through other tools or scripts.
