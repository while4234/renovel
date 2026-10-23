# 图片皮肤开发与验收记录

日期：2026-10-23。功能分支：`codex/image-skins`。本节记录图片皮肤初版验收，资源版本 `20261023k`；后续玻璃质感优化见文末。

## 验收范围

Windows 使用实际安装的 NSIS Release 应用，通过原生窗口操作；Android 使用 API 37 `renovel-test` 模拟器中的原生 arm64 Release APK，通过系统文档选择器上传图片。没有连接物理 Android 手机，本记录不代表物理手机验收。

浏览器检查作为尺寸与样式补充，未代替安装包检查。测试图片是本次生成的同系列二次元图：电脑横图、手机竖图；原图和界面截图保留在本机 `.codex/acceptance-custom-skin-*.png` 与 `.codex/skin-*.png`，不进入版本库。

## 已完成的操作

| 项目 | Windows 安装版 | Android 原生 APK |
|---|---|---|
| 四种模式 | 日间、夜间、自定义、跟随系统 | 四种模式；实际修改设备明暗偏好验证系统跟随 |
| 主页面 | 项目、模型、提示词、同步、应用设置逐页点击 | 上述页面逐页点击，检查日间及自定义背景 |
| 工作台 | 五个阶段与章节详情；日间、自定义均逐阶段检查 | 章节列表、改写与合并正文，日间及自定义实读 |
| 弹窗 | 新模型、项目设置基础/模型/提示词及其三个页签、阅读对比 | 系统图片选择器、阅读对比 |
| 上传与生成 | 真实文件选择；横图与竖图分别上传 | 原生 SAF 选图；横图与竖图分别上传 |
| 裁剪 | 双比例真实预览、焦点拖动及缩放 | 双比例预览、触摸焦点及缩放 |
| 多皮肤管理 | 保存并应用、仅保存、编辑、切换、二次删除 | 同左；同时保存两张图验证皮肤库 |
| 恢复 | 重启和覆盖安装后保留选择与图片 | force-stop/relaunch 和覆盖安装后保留选择与图片 |
| 当前皮肤删除 | 删除后回退夜间，另一张皮肤仍可应用 | 同左 |

Windows 重点核查了此前的黑框、白字和紫色主按钮：表面、边框、文字与主按钮现在来自共享语义 token。夜间保留既有紫色预设；日间使用蓝色；自定义颜色根据图片生成。

原有模型未清空：Windows 有效模型为 25 个；Android 模拟器保留原有 8 个验收模型。直接打开旧 Workbench 内页曾缺少外层数据桥，现规范化到完整 host 并保留受支持的深链。

## 尺寸与可读性

- 桌面补充检查：1280×800、1024×768。
- Android 原生 APK 实际改变显示尺寸检查：320×740、390×844、402×874、440×956、844×390；结束后恢复 390×844。
- 同步在右上、设置在右下，两个独立 44px 高触控区域，文字水平与垂直居中。补充浏览器测量两项高度均 44px、居中偏差为 0、无横向溢出。
- 样例皮肤生成的正文/次要文字/按钮对比度均达到界面显示的 AA 阈值；横图样例约 14.91/9.82/5.41，竖图样例约 15.30/10.08/5.31。
- 壁纸只绘制在文档根层；正文和对比阅读使用一层半透明表面，内部文字容器透明，避免叠加遮罩。
- 对比弹窗打开时隐藏旧应用根层，防止背后正文、顶栏或统计栏透出；关闭动画结束后应用恢复。移动端样式仅保留阅读布局约束，删除了覆盖统一阅读底色的强制透明规则。

## 自动检查与构建

以下检查已通过本轮代码：

```text
npm --prefix apps/ui run typecheck
npm --prefix packages/skin run typecheck
npm --prefix apps/ui run test:unit       # 175/175
npm --prefix packages/skin test          # 24/24
npm run test:contracts
npm run build
npm run test:e2e
git diff --check
```

`test:e2e` 是现有启动/接口冒烟，不等同于完整视觉验收；视觉和上传 CRUD 由上方安装版操作覆盖。Android arm64 Release 构建和 APK v2 签名验证已通过；Windows Release EXE、MSI、NSIS 已生成。

全工作区 `cargo fmt --all --check` 遇到未修改的 storage 文件已有格式差异；本次 bridge 文件的定向格式检查通过。没有把该无关文件混入本功能。

## 安装产物

最终两端安装后，重新点击了章节正文、查看对比和关闭返回。电脑与 Android 的阅读面板均显示同一裁剪壁纸，正文与对比面板使用统一阅读底色；没有底层正文、顶栏或统计栏透出，关闭弹窗后工作台正常恢复。

| 产物 | 路径 | SHA-256 |
|---|---|---|
| Windows EXE | `target/release/renovel-native.exe` | `1467591BC80DF265B42E570C1C9757EA98D1EDB3DF1FDD4177AEC2BBADCCB459` |
| Windows NSIS | `target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe` | `0C8F05941D4FE70D7FF829F36BFA314F8932ACAD61F68DC30270E57AE4CD578C` |
| Windows MSI | `target/release/bundle/msi/Renovel_0.1.0_x64_en-US.msi` | `714895D324F3032FA8C12ABFBEFF0C80098A7050EE1233016392371B17E9E298` |
| Android APK | `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk` | `D431CF6BC1022A5411F921BA116A1E8DE540C3BAD734CF653407F91046789EE2` |

NSIS 安装程序退出码为 0；APK 覆盖安装成功。实际安装 APK 回读后的 SHA-256 与上表一致。Windows 安装后的 EXE 与原始 Release EXE 仅相差 Tauri 写入的三个字节安装类型标记 `UNK→NSS`，其余字节完全一致。安装产物不提交到 Git。

最终阅读证据：`.codex/skin-desktop-custom-reader.png`、`skin-desktop-custom-compare.png`、`skin-desktop-compare-closed.png`，以及对应的 `skin-android-*.png`。日间各阶段和项目设置页签、皮肤 CRUD、系统明暗切换及尺寸证据也保存在该目录。

## 后续开发约束

任何代码逻辑改动都必须重新打包 Windows 和 Android，安装并实际点击受影响流程；两端构建串行执行，避免共享 UI dist 被另一构建清理。该要求同时记录在项目长期记忆与交接文件中。

## 2026-10-23 — 自定义皮肤玻璃质感优化

- 资源版本 `20261023l`。自定义模式的共享表面、输入框、侧栏、卡片、弹窗和 Arco 面板改用半透明语义色；玻璃边缘高光与轻度模糊由共用运行时注入。日间、夜间、跟随系统的实体表面未改。
- 壁纸层恢复完整可见度，并减轻原先的全屏暗化。正文与阅读对比维持单层 62% 底色，背景可辨认且长文本可读。
- Android API 37 `renovel-test` 模拟器安装最终 arm64 Release APK，经系统文件选择器选择用户提供的第 6 张照片，在手机裁剪预览后保存并应用为 `PortraitGlass`。检查了设置、项目列表、模型、提示词、同步、工作台和章节正文；force-stop 重启以及最终 APK 覆盖安装后，照片和当前皮肤仍保留。
- Windows 安装最终 NSIS Release 后实际打开项目、模型、提示词、同步和设置页面，确认原先的大块黑色面板可透出当前壁纸；原有 25 个模型仍能加载。
- 验证：`packages/skin` 类型检查与 24/24 测试、UI 类型检查与 175/175 测试、UI 构建、Android Release/v2 签名、Windows EXE/MSI/NSIS 构建及 `git diff --check` 均通过。安装版安卓 APK 回读 SHA-256 与构建产物一致。
- 本机截图：`.codex/glass-final-settings.png`、`.codex/glass-final-projects.png`、`.codex/glass-final-reader.png`。测试照片、截图、安装包仅保留本机，不入 Git。没有物理 Android 手机连接。

| 最终产物 | SHA-256 |
|---|---|
| `target/release/renovel-native.exe` | `36E9924ACD842AC0B4E9AA1870FF2FFC23FB12B6B22EE8EC10745C321C4CC31B` |
| `target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe` | `56BE988086E1870A5B5B7B5F1A109639D500C35FC9FDCE3E796BEA1B2B65CE90` |
| `target/release/bundle/msi/Renovel_0.1.0_x64_en-US.msi` | `157D1D1BD25F7935E14E1DFE7E8E1D0806E40F38FC92A30797D51419574A15F3` |
| `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk` | `54F96898DCC8C0CA556CDD5F760506D0F9B11A703B6AE33A1180A200E424778C` |
