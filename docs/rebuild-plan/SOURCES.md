# 材料与公开来源

公开文档核验日期：2026-09-30。此包没有执行实际项目代码、付费模型调用或设备测试。

## 用户材料

`通用NSFW.json`：仅从用户原文件读取结构；五个顶层字段、两个二次编码JSON字段、13个类别及13个类别规则。原文件内容不复制为产品内置提示词，原文件也不放入本开发包。

`UI.zip`：已检查25张PNG，功能索引见UI_MAP。截图只能说明可见界面，不能证明代码实现、成功调用或平台支持。

原始文件SHA-256和逐图条目在SOURCE_AUDIT.json。当前未获得源码仓库、旧数据库或pr-pipeline技能正文；不能据此包宣称已满足未知仓库的全部约束。PR-00须读取实际环境。

## 公开一手资料

来源只用于协议/平台能力依据；架构、PR划分、默认值、范围外不变算法、质量容差和验收指标是本方案的设计。模型/接口会变，实施与发行前都要再次核验。

### [S01] Tauri Frontend Configuration

`https://v2.tauri.app/start/frontend/`

用途：静态前端、SPA与前后端关系。

### [S02] Tauri Architecture

`https://v2.tauri.app/concept/architecture/`

用途：WebView与Rust宿主；用于架构依据，不直接承诺浏览器运行Rust宿主。

### [S03] Tauri Project Structure

`https://v2.tauri.app/start/project-structure/`

用途：原生/移动入口与前端打包组织。

### [S04] Apple Choosing Background Strategies

`https://developer.apple.com/documentation/BackgroundTasks/choosing-background-strategies-for-your-app`

用途：后台时限与系统调度。

### [S05] Apple Long-running Tasks on iOS/iPadOS

`https://developer.apple.com/documentation/BackgroundTasks/performing-long-running-tasks-on-ios-and-ipados`

用途：新后台能力存在；仍非无条件无限运行保证。

### [S06] OpenAI GPT-5.6 Sol model

`https://developers.openai.com/api/docs/models/gpt-5.6-sol`

用途：精确模型ID、别名与effort枚举。

### [S07] OpenAI GPT-5.6 Terra model

`https://developers.openai.com/api/docs/models/gpt-5.6-terra.md`

用途：Terra精确能力。

### [S08] OpenAI GPT-5.6 Luna model

`https://developers.openai.com/api/docs/models/gpt-5.6-luna`

用途：Luna精确能力。

### [S09] OpenAI GPT-6 Astra model

`https://developers.openai.com/api/docs/models/gpt-6-astra`

用途：Astra推理选项。

### [S10] OpenAI current model guidance

`https://developers.openai.com/api/docs/guides/latest-model`

用途：GPT-6方言字段与采样约束；页面会变化，实施时再次核验。

### [S11] Claude Effort

`https://platform.claude.com/docs/en/build-with-claude/effort`

用途：Opus各版本effort差别及output_config。

### [S12] Claude API usage primer

`https://platform.claude.com/docs/en/claude_api_primer`

用途：thinking模式与temperature约束。

### [S13] Kimi K3 quickstart

`https://platform.kimi.com/docs/guide/kimi-k3-quickstart`

用途：K3调用ID及推理。

### [S14] Kimi model parameter reference

`https://platform.kimi.com/docs/api/models-overview`

用途：K3枚举、固定temperature与K2.x区别。

### [S15] Claude List Models

`https://platform.claude.com/docs/en/api/models/list`

用途：分页以及可能返回的capabilities。

### [S16] Rust regex crate documentation

`https://docs.rs/regex/latest/regex/`

用途：语法限制与byte offsets。

### [S17] Chrome File System Access

`https://developer.chrome.com/docs/capabilities/web-apis/file-system-access`

用途：功能检测、用户手势、文件/目录与降级。

### [S18] Tauri Dialog plugin

`https://v2.tauri.app/plugin/dialog/`

用途：平台文件URI与选择器；具体保存能力需要真机验证。

### [S19] Apple Human Interface Guidelines: Layout

`https://developer.apple.com/design/human-interface-guidelines/layout`

用途：视觉参考入口；网页正文依赖JS，本次不据此宣称具体token数值为Apple官方规定。

### [S20] Tauri Capabilities

`https://v2.tauri.app/security/capabilities/`

用途：原生权限边界与适用限制。

### [S21] DeepSeek Your First API Call

`https://api-docs.deepseek.com/`

用途：当前Flash调用名与Pro调用名。

### [S22] DeepSeek Thinking Mode

`https://api-docs.deepseek.com/guides/thinking_mode/`

用途：推理强度与采样限制。

### [S23] Google Gemini thinking

`https://ai.google.dev/gemini-api/docs/generate-content/thinking`

用途：thinkingLevel/thinkingBudget存在，与本项目锁默认的产品决策区分。

### [S24] Tauri prerequisites: iOS

`https://v2.tauri.app/start/prerequisites/`

用途：iOS构建要求macOS与Xcode。

## 核验限制

本次没有核验官方 `deepseek-v4.1-pro` ID；官方入口仍列 `deepseek-v4-pro`。这不等于证明其他网关不存在该命名。未验证的网关映射应作为自定义配置单独验证。

Apple HIG入口正文未完整解析，具体视觉token均明确为设计建议；本次参考了已可读取的Apple后台文档，而非根据旧经验断言所有新后台API均不可用。

没有用户API凭据、项目代码或原生设备，因此“文档中支持”“本项目将实现”“已完成真实测试”严格分开。

---
