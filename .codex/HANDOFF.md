# Project Handoff

Last updated: 2026-10-09 22:52 +08:00
Project root: `D:\workspace\reNovel`
Branch: `main`
Status: done

## Current Goal
让 Android 端的 Custom OpenAI Compatible 模型配置可以稳定访问同一局域网中的 AI2API，例如 `192.168.1.6:8787/v1`。

## Current Position
已完成 URL 规范化和局域网 HTTP 配置传递。安卓旧工作台与 React 模型页都会把裸地址补成 `http://...`；私有、回环、链路本地和 Tailscale 地址会带上后端已有的 `allowInsecureHttp` 显式配置，公网 HTTP 仍保持拒绝。

## Recent Actions
- 新增 `apps/ui/src/provider-url.ts`，统一规范化 Base URL 和本地 HTTP 判断。
- 更新 `apps/ui/src/workbench-bridge.ts`，覆盖获取模型列表、测试连接、保存模型和已保存凭据匹配。
- 更新 `apps/ui/src/App.tsx`，让新模型管理页使用同一规则。
- 增加 URL 单测和安卓旧工作台桥接请求回归测试。
- 重新生成 UI 与 Android arm64 Release APK。

## Changed / Relevant Files
- `apps/ui/src/provider-url.ts`: Base URL 规范化与本地 HTTP 判定。
- `apps/ui/src/workbench-bridge.ts`: 旧安卓工作台到服务端模型接口的适配。
- `apps/ui/src/App.tsx`: 新模型页的保存和配置读取。
- `apps/ui/test/provider-url.test.mjs`: URL 规则测试。
- `apps/ui/test/workbench-execution.test.mjs`: LAN AI2API 桥接请求测试。
- `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`: 最终构建产物（忽略目录）。

## Validation
- `npm.cmd --prefix apps/ui run typecheck` -> passed。
- `npm.cmd --prefix apps/ui run test:unit` -> 80 passed。
- `node scripts/run-cargo.mjs test -p renovel-providers` -> 11 passed。
- `node scripts/run-cargo.mjs test -p renovel-server --lib` -> 30 passed。
- `npm.cmd run build:android:release` -> passed；APK v2 签名校验通过。
- Android emulator `toybox nc -z 10.0.2.2 8787` -> passed，宿主 AI2API 端口可达。
- APK SHA-256: `A7102DD39C87A5C1518051671F3BDFB1D0AD129A49B9770293B1898FC8A0A88`。

## Blockers / Risks
- 工作区存在与本任务无关的既有修改和大量 `.codex/` 诊断文件；提交时只暂存本任务文件与 Git Notes。
- 尚未在用户的实体手机上安装最终 APK；需要安装本次 arm64 APK 后用 `http://192.168.1.6:8787/v1` 重新获取模型列表。

## Next Steps
1. 将最终 APK 安装到实体 Android 手机并重新测试模型列表。
2. 若手机仍超时，再检查 Windows 防火墙和路由器 AP 隔离；此时 URL 校验层已修复。

## Notes For Next Session
- 不要把 API Key、OAuth 凭据或 `.codex/` 运行产物加入提交。
- 输入完整 URL 推荐写成 `http://192.168.1.6:8787/v1`；即使省略协议，当前新桥接也会为局域网地址补全。
