# 统一外观与图片皮肤

RENovel 的外观由 `packages/skin` 维护。React 外层和旧版 Workbench 都使用同一套模型、调色板、IndexedDB、主题应用和图片处理逻辑。旧版适配器不再复制算法或预设。

## 图片背景

- 用户图片在本机校验、裁剪、取色；图片不会发到模型供应商，也不加入同步协议。
- PNG、JPEG、WebP，最多 10 MiB、4000 万像素；保留最长边 2048px 的缩小原图。
- 每张皮肤保存 1600×900 桌面裁剪与 900×1600 手机裁剪。焦点、缩放可编辑。
- 每个文档只有一个固定壁纸层，按 CSS 视口宽度选择资源（≤900px 使用手机图）。切换项目、模型、模板、同步、设置或工作台时保持同一背景。
- 自定义模式将卡片、侧栏、表单、弹窗和旧版 Workbench 的语义表面映射为半透明玻璃层，使用轻度背景模糊和边缘高光；其他三种模式保留不透明的原有配色。
- 工作台正文和对比阅读面板使用单层约 62% 的半透明阅读底色，内层不再重复覆盖黑底或白底，壁纸仍可辨认而长文本保持清晰。
- 各文档独立创建并释放 Object URL；皮肤切换、删除和卸载会释放旧 URL。

## 边界与存储

- `model.ts` 定义 dark/light/system/custom、皮肤记录、语义 token 和预设。
- `palette.ts` 使用确定性 RGB 分桶取色；正文、次要文字、按钮文字在对应表面上的对比度至少 4.5:1。
- `crop.ts` / `image-processor.ts` 共用真实裁剪、原生 EXIF 方向及校验。优先 Worker/OffscreenCanvas，失败时回退 Canvas。
- `store.ts` 使用 `renovel-skins-v1` 的 skins/assets 两个 store；localStorage 只存当前选择与轻量 token 快照。
- 旧 `renovel-theme` 的 dark/light/system 会迁移。无配置默认夜间；删除当前自定义皮肤回退夜间。
- `runtime.ts` 管理壁纸、系统主题、跨文档事件和最后一次选择的应用。重复通知复用图片 URL；过期读取失败不会阻止更新的选择。
- `legacy-theme.ts` 是旧版硬编码 CSS 的统一语义兼容边界；新增页面必须映射到共享 token。不得在新页面维护独立颜色预设。
- Android 通过已有 SAF 文档授权读取图片，再转换为内存 File 进入共享管线，避免相册临时 URI 在 WebView 内失效。

## 构建与验收要求

`scripts/build-legacy-skin.mjs` 将共享 TS 入口和 Worker 打包到旧版资源目录。`patch-legacy-skin.mjs` 只修复一个可验证的强制暗色启动锚点，匹配缺失或重复时必须失败。

任何逻辑改动都要重新打包 Windows 和 Android，并安装运行验证。两个平台的构建必须串行执行，因为都会清理并重建 `apps/ui/dist`。

必须覆盖四种模式、图片上传/焦点/缩放/保存/仅保存/编辑/切换/刷新恢复/删除，以及项目、模型、模板、同步、设置、工作台各阶段、章节正文和对比阅读。仅浏览器模拟或单元测试不能代替安装包验收。

Android 的 Tauri/Tao 依赖必须包含 IPC 唤醒修复（tao ≥0.36）；较旧版本的系统选择器结果可能直到下一条 IPC 才返回。相关上游：[Tauri #14994](https://github.com/tauri-apps/tauri/issues/14994)、[Tao #1271](https://github.com/tauri-apps/tao/pull/1271)。
