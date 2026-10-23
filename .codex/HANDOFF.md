# Project Handoff

Last updated: 2026-10-23 19:52 +08:00
Project root: D:/workspace/reNovel
Branch: codex/image-skins
Status: done

## Current Goal
统一主题与图片自定义皮肤已开发并完成双端安装验收；裁剪壁纸贯穿主页面、项目工作台、章节正文和阅读对比。

## Current Position
功能提交 `79c755e`，本地功能分支，未push。最终资源版本 `20261023k`。Windows NSIS与Android arm64 Release APK均重新构建、覆盖安装并实际运行；产物SHA和验收范围见 `docs/skin-acceptance.md`。当前电脑和模拟器都保留测试自定义皮肤并打开正文。

## Recent Actions
- React与旧Workbench共用packages/skin，统一四模式、语义token、IndexedDB、裁剪取色/Worker、事件和Object URL生命周期。
- 完成响应式设置与皮肤库、真实横/竖双裁剪预览、焦点缩放、保存/仅保存/编辑/切换/二次删除、当前删除回夜间与重启恢复；双端实际上传两张已生成动漫图验证。
- 统一模型/模板/同步/懒加载工作台/正文硬编码配色。修复Arco body强制暗色和正文自引用文字变量；日间各阶段与项目设置各分区、提示词三个页签均已实际点击检查。
- 图片成为每文档固定壁纸，正文/对比仅单层80%阅读底色。对比打开时隐藏整个旧#app防止底层文字/顶栏/统计透出，关闭后自动恢复；移除移动布局强制透明背景，表面全部由共享语义层控制。
- Android SAF授权读取转内存File；Tauri2.12.2/Tao0.37.1解决选择器IPC唤醒；原生桥同步系统栏；Gradle内存配置固化。
- Windows原有25个有效模型仍在；顶层旧Workbench缺host桥导致的假空列表已通过规范化深链修复。不修改SQLite schema、HTTP API或同步协议。

## Changed / Relevant Files
- `packages/skin/src/` 与 `test/`：共享核心、旧语义边界及回归。
- `apps/ui/public/workbench/{settings-center.js,mobile.css,shell-overlay.js,bridge.js,sync-center.js,index.html}`：设置/导航/布局；skin-runtime.js与image-worker.js由脚本生成。
- `apps/ui/src/{skin-adapter.ts,skin-image-picker.ts,workbench-entry.ts,workbench-frontend.tsx,main.tsx,styles.css}`：外层和原生适配。
- 构建/启动补丁脚本、Cargo依赖、Android bridge及native CSP。
- `docs/skin-system.md`、`docs/skin-acceptance.md`、`GIT_NOTES.md`：架构、验收与提交记录。

## Validation
- UI typecheck与skin typecheck通过；UI175/175、skin24/24通过；contracts、root build、test:e2e通过。
- Windows EXE/MSI/NSIS与Android arm64 Release/v2签名均通过，最终日志 `.codex/skin-{desktop,android}-build-k.log`。
- Windows安装版：四模式、所有主页面、模型/项目弹窗、工作台1–5阶段、章节正文和原文/改写对比、CRUD与覆盖安装恢复已检查。
- Android API37模拟器原生APK：四模式、主页面、SAF上传CRUD、章节/对比及关闭返回、系统night yes/no切换、重启恢复；320/390/402/440和844横屏。最后恢复390×844。
- 最终k两端再次实点章节/查看对比/关闭，背景和阅读底色统一，无底层UI透字。图片证据 `.codex/skin-desktop-custom-reader.png` 与 `skin-android-custom-reader.png` 等。
- 最终安装APK回读hash与产物一致；Windows安装EXE与release仅3字节Tauri bundle marker UNK→NSS不同。
- 旧哈希bundle与HEAD基线仅主题启动锚点差异（规范化CRLF后核对），未大范围改写生成代码；git diff --check通过。

## Blockers / Risks
- 没有物理Android手机连接，本轮Android范围是模拟器中的真实安装APK，不能宣称实体手机验收。
- workspace cargo fmt全量检查被未修改storage文件已有格式差异阻止；本次bridge定向格式通过，无关文件未混入提交。
- 大量既有未跟踪资料/数据库/日志/小说/heap dump及本轮测试图片、安装包保留本地，未提交；不得批量git add或清理。

## Next Steps
1. 功能已完成；可使用验收记录所列NSIS/APK在用户其他设备上安装检查。
2. 后续任何逻辑修改均重新打包Windows与Android、安装并点击受影响流程；两端构建必须串行，不能同时清理apps/ui/dist。

## Notes For Next Session
- 长期双端重打包与实际验收要求已写项目记忆。禁止Luna；本轮代理GPT5.6Sol Max。
- Windows原生只用node_repl @oai/sky，窗口名Renovel；重启后重新选live窗口，别复用捕获旧窗口的导航函数。UIA输入后缓存会失效，下一indexed操作前重新getstate。
- adb在 `.codex/toolchains/android-sdk/platform-tools/adb.exe`；package `com.while4234.renovel`。现有 `renovel-test` AVD在用户 `.android/avd`，启动时覆盖toolchains/env.ps1设置的ANDROID_AVD_HOME；使用Start-Process Hidden和-no-window。
- 测试图 `.codex/acceptance-custom-skin-desktop.png`、mobile.png；Android `/sdcard/Download/renovel-skin-{mobile,desktop}.png`。Windows保存皮肤“星海图书馆 · 电脑横屏”，Android“Anime-Mobile”。
