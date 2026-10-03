# Project Handoff

Last updated: 2026-10-03 09:28 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: done

## Current Goal
修复创建项目时把项目提示词误写成全局通用模型规则的问题，并让项目提示词在项目设置中独立保存、可修改且不影响其他项目；重新生成 Windows 与 Android 产物。

## Current Position
项目创建现在只读取已选全局模板，把规则副本写入该项目的 `project_settings.strategyJson.templateDocument`。项目读取、章节分类和运行时服务优先使用这份副本；全局模板管理仍只在显式模板操作中写入全局模板。

## Recent Actions
- 移除 `create_project` 中通过 `POST /api/templates` 创建全局模板的副作用。
- 为项目创建和 `update_project` 增加项目设置副本读写，并让旧版 workbench 的项目编辑保存规则时走 CAS 设置接口。
- 服务端运行时优先读取项目本地模板副本，补充项目本地规则优先级回归测试和设置依赖失效映射。
- 通过工作区 Clippy、服务端测试、UI 类型检查/14 项单元测试、Web/Rust 构建和严格发布检查。
- 提交 `bd46d14`：`fix: isolate project prompt rules from global templates`。

## Changed / Relevant Files
- `apps/ui/src/workbench-bridge.ts`: 项目提示词副本的创建、读取、保存和运行时分类桥接。
- `apps/server/src/lib.rs`: 项目本地模板加载路径及回归测试。
- `crates/application/src/settings.rs`: `strategy.templateDocument` 的派生结果失效依赖。
- `apps/ui/test/ui-baseline.test.mjs`: 防止项目创建重新调用全局模板创建接口的契约测试。
- `apps/native/src-tauri/src/lib.rs`: 清理桌面/移动窗口命令的 Clippy lint，保持两端构建门禁通过。
- `artifacts/private/renovel-0.1.0/`: 被 Git 忽略的本地发布包、清单和 SHA-256。

## Validation
- `node scripts/run-cargo.mjs test --workspace --no-fail-fast` -> pass。
- `node scripts/run-cargo.mjs clippy --workspace --all-targets -- -D warnings` -> pass。
- `node scripts/run-cargo.mjs fmt --all -- --check` -> pass。
- `node scripts/run-cargo.mjs test -p renovel-server --no-fail-fast` -> pass，16 tests。
- `npm.cmd run lint:ui`, `npm.cmd --prefix apps/ui run typecheck`, `npm.cmd run test:contracts`, `npm.cmd --prefix apps/ui run test:unit` -> pass，14 UI tests。
- `npm.cmd run build`, `npm.cmd run build:desktop`, `npm.cmd run release:check -- --strict` -> pass。
- Direct Gradle `:app:assembleArm64Debug --rerun-tasks -x :app:rustBuildArm64Debug --no-daemon` -> pass。

## Blockers / Risks
- `npx.cmd tauri android build --debug --target aarch64` 在本 Windows 主机仍因无创建 `jniLibs` 符号链接权限而失败；已用同一生成项目、同一 arm64 Rust release 库和直接 Gradle 完成 APK，作为仓库记录的 Windows 平台限制。
- 尚未推送、签名或生成 WiX/NSIS 安装包。

## Next Steps
1. 从 `artifacts/private/renovel-0.1.0/` 取用本次本地发布包进行人工验收。
2. 若主机启用 Windows Developer Mode，可再运行标准 `npx.cmd tauri android build --debug --target aarch64` 做包装器路径复核。
3. 后续项目设置改动继续保持 `templateDocument` 的项目级边界，并保留全局模板的显式管理入口。

## Notes For Next Session
- Windows EXE：`target/release/renovel-native.exe`。
- Android APK：`apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/debug/app-arm64-debug.apk`。
- 本次构建哈希见 `artifacts/private/renovel-0.1.0/manifest.json` 和 `SHA256SUMS.txt`；产物目录不要加入 Git。
