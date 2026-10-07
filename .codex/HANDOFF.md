# Project Handoff

Last updated: 2026-10-07 20:24 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: done

## Current Goal
修复 Android 查看对比弹层无法滚动、触摸滑到底层标注阅读页的问题，并完成桌面端与 Android 重新打包和真实模拟器验收。

## Current Position
已完成。对比弹层现在覆盖完整移动端视口，弹层 body 是唯一纵向滚动容器；背景页面锁定，滑动不会再改变底层章节。

## Recent Actions
- 更新 `apps/ui/public/workbench/mobile.css`：固定对比弹层、隐藏 wrapper 溢出、锁定 body、启用 body `overflow-y:auto`、`overscroll-behavior: contain` 和 `touch-action: pan-y`。
- 将对比内容内部层改为内容流，由 modal body 负责滚动，避免块布局撑开滚动层。
- 添加 UI 回归测试，覆盖背景锁定、弹层高度、滚动、触摸和 overscroll 约束。
- Android 模拟器安装 arm64 Release APK，打开真实“查看对比”界面并执行触摸滑动；弹层 `scrollTop` 从 0 变为 520.76，底层章节 `scrollTop` 保持 0；关闭后 overflow 恢复。

## Changed / Relevant Files
- `apps/ui/public/workbench/mobile.css`: 移动端比较弹层滚动和背景锁定规则。
- `apps/ui/test/ui-baseline.test.mjs`: Android 对比滚动回归断言。
- `GIT_NOTES.md`: 本次修复、构建产物和验收记录。
- `.codex/android-compare-fixed-before.png`: 模拟器弹层初始截图（未跟踪验收产物）。
- `.codex/android-compare-fixed-after-swipe.png`: 模拟器向下滑动后的截图（未跟踪验收产物）。

## Validation
- `npm.cmd --prefix apps/ui run test:unit` -> 58/58 passed。
- `npm.cmd run typecheck` -> passed。
- `npm.cmd run lint:rust` -> passed。
- `node --check apps/ui/public/workbench/bridge.js` and `git diff --check` -> passed。
- `npm.cmd run build:desktop` -> passed; `target/release/renovel-native.exe`, SHA-256 `A68BAE8A590DDD62D8653029F48D16A0E6C8D097421F5080E1F2A8C13D95708D`.
- `npm.cmd run build:android:release` -> passed; `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`, SHA-256 `8EAAF421E8AE603713ADCBC101CAFE75DE9818046E6B65D420889DB35DE18260`.
- APK v2 signature verification -> passed。
- `npm.cmd run release:check -- --strict` -> passed。

## Blockers / Risks
- none
- `.codex/` runtime databases, screenshots, logs, and APK checks remain untracked and must not be committed.

## Next Steps
1. 提交本次 CSS、测试和 Git notes 更新。
2. 推送 `main` 到 `origin`。
3. 后续移动端修改继续按 vivo X90 Pro、iPhone 18 Pro、iPhone 18 Pro Max 参考尺寸验收。

## Notes For Next Session
- Arco Modal 的 `class="compare-dialog"` 位于 `.arco-modal-container`；选择器需要同时约束 container、wrapper、modal body。
- Android API 37 模拟器可通过 `adb forward tcp:9223 localabstract:webview_devtools_remote_<pid>` 连接 WebView CDP；使用真实 `adb shell input swipe` 加截图验证滚动归属。
