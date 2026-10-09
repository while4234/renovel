# Project Handoff

Last updated: 2026-10-09 23:34 +0800
Project root: `D:\workspace\reNovel`
Branch: `main`
Status: pushed to origin/main

## Current Goal
完成 AI2API 局域网模型配置修复，并重新打包电脑端与移动端后提交、推送代码。

## Current Position
reNovel 已支持 Android 端输入 `192.168.1.6:8787/v1` 或完整的 `http://192.168.1.6:8787/v1`。桥接层会规范化局域网地址并传递后端已有的 `allowInsecureHttp` 配置；公网 HTTP 仍保持拒绝。AI2API 已验证可从宿主机局域网地址访问。

## Recent Actions
- 新增 `apps/ui/src/provider-url.ts`，统一 Base URL 规范化和本地 HTTP 判定。
- 更新 `apps/ui/src/workbench-bridge.ts` 与 `apps/ui/src/App.tsx`，覆盖模型发现、测试、保存和凭据匹配。
- 增加 URL 和安卓旧工作台桥接回归测试。
- 重新打包 Windows MSI/NSIS 与 Android arm64 Release APK。

## Changed / Relevant Files
- `apps/ui/src/provider-url.ts`
- `apps/ui/src/workbench-bridge.ts`
- `apps/ui/src/App.tsx`
- `apps/ui/test/provider-url.test.mjs`
- `apps/ui/test/workbench-execution.test.mjs`
- `GIT_NOTES.md`

## Validation
- `npm.cmd run build:desktop:installer` -> passed; MSI and NSIS installers generated.
- `npm.cmd run build:android:release` -> passed; APK v2 signature verification passed.
- UI unit tests: 80 passed.
- `node scripts/run-cargo.mjs test -p renovel-providers`: 11 passed.
- `node scripts/run-cargo.mjs test -p renovel-server --lib`: 30 passed.
- `origin/main` 已与当前本地 HEAD 同步。
- Desktop MSI SHA-256: `1FAE3B92F3D6B952FE4E63FDEAAE89733A9E508666CFF468A95F0984B5B7F9A4`.
- Desktop NSIS SHA-256: `62B6637D419D1D95397E2E27E3B1130B8493C9A42623A6D63607548E4AFAC5F8`.
- Android APK SHA-256: `A7102DD39C87A5C1518051671F3BDFB1D0AD129A49B9770293B1898FC8A0A88`.

## Blockers / Risks
- 工作区仍有与本任务无关的既有修改和大量 `.codex/` 诊断文件；它们未暂存、未提交。
- 最终 APK 尚未安装到用户实体手机；需要安装后用 `http://192.168.1.6:8787/health` 和应用内模型列表做现场验证。

## Next Steps
1. 将 Android arm64 APK 安装到实体手机。
2. 用 `http://192.168.1.6:8787/health` 和应用内模型列表做现场验证。
3. 若手机无法访问健康检查，再检查 Windows 防火墙和路由器 AP 隔离。

## Notes For Next Session
- 不要把 API Key、OAuth 凭据或 `.codex/` 运行产物加入提交。
- 电脑端安装包位于 `target/release/bundle/msi/` 和 `target/release/bundle/nsis/`。
- Android arm64 APK 位于 `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/`。

## 2026-10-10 — 女生宿舍章节标准化交付

- 本次章节修复提交 `a2870c1` 已包含在 `origin/main`；`git push origin main` 返回 `Everything up-to-date`。
- `C:\Users\RondleLiu\Downloads\女生宿舍_标准章节标题.zip` 已完成 16 个 TXT 的标题标准化，真实解析得到 154 个章节、无切分警告、无残留规则式标题；SHA-256 `3E6915D6801441EE2DC0F64085409285A99E76E8F8D08B2C8387608C4EDCAFDB`。
- 桌面端 `target/release/renovel-native.exe` 已重新构建，SHA-256 `AA66476A2A801BE46677C2E0204B4B98C9483A65596B644AC2DB418AA1355228`。
- Android arm64 release APK 已重新构建并通过 `apksigner` v2 校验，SHA-256 `A7102DD39C87A5C1518051671F3BDFB1D0AD129A49B9770293B1898FC8A0A88`。
- 《夜行歌》按用户确认保留现状，未修改代码。
