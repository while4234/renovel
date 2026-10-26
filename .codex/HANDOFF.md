# Project Handoff

Last updated: 2026-10-26 12:40 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: implementation and native acceptance complete; commits `02b1bf5` and `47abc54` pushed to `origin/main`.

## Current Goal
优化角色立绘与场景插画一键生成提示词的上下文拼接：模板改写规则同时作用于文生图和图生图，用户补充在规则之后追加并覆盖剧情设定；图生图只省略参考图绑定角色的外貌描述，未绑定的路人等角色仍可描述外貌。

## Current Position
- `IllustrationPromptTemplateSnapshot` 新增可选 `rewriteContext`，保存通用和场景改写规则；V1/V2 旧快照仍可读取。
- 服务端在两种生成模式都按“模板改写规则 → 用户补充要求”合并 `userInstructions`；用户补充优先于模板规则，整体优先于剧情设定。
- 文生图系统规则明确保留用户指定的韩国美女、妆容、肤色、体型等外貌要求。
- 图生图系统规则明确：参考图绑定角色由参考图提供外貌，最终提示词不重复脸部、五官、脸型、发型、肤色、体型等；参考图服装/动作/背景不视为必须保持；未绑定的路人和其他角色可按剧情描述外貌。
- 图生图实测输出保留白色泳衣与动作/场景约束，未出现绑定角色的娃娃脸等外貌措辞；场景实测同时输出未绑定中年男性的短发和灰色风衣。

## Changed / Relevant Files
- `apps/server/src/illustration_prompts.rs`: 模板改写上下文冻结、两种模式合并、文生图/图生图优先级和外貌边界规则、回归测试。
- `apps/server/src/illustration_tests.rs`: 模板快照和提示词任务集成测试。
- `crates/domain/src/illustrations.rs`, `crates/application/src/illustrations.rs`: 快照 DTO 兼容字段。
- `contracts/illustration.schema.json`, `packages/contracts/src/illustration.ts`: `rewriteContext` 可选合同字段。
- `apps/ui/src/illustrations/generation-panel.tsx`, `apps/ui/src/illustrations/batch-generation.tsx`, `apps/ui/public/workbench/illustrations.js`: 生成说明文案。
- `docs/illustration-contract.md`, `docs/illustration-prompt-sources.md`: 数据合同和上下文来源说明。

## Validation
- `cargo fmt --all -- --check`: passed.
- `cargo test -p renovel-server --lib illustration_prompts -- --nocapture`: 16 passed, 0 failed.
- `cargo test -p renovel-server --lib illustration_tests -- --nocapture`: 27 passed, 0 failed.
- `cargo test -p runtime-core --lib illustrations -- --nocapture`: 34 passed, 0 failed.
- `npm.cmd run test:contracts`: passed (102 definitions, 42 HTTP operations, 5 bridge commands).
- `npm.cmd --prefix apps/ui run typecheck`: passed.
- Targeted UI illustration suite (`illustrations`, `illustration-navigation-ui`, `illustration-responsive-ui`, `scene-generation-ui`, `image-submission-ui`, `illustration-batch`): 49 passed, 24 skipped, 0 failed.
- `git diff --check`: passed.
- Serial release commands passed: `npm.cmd run build:desktop:installer`, `npm.cmd run build:android:release`, `npm.cmd run release:check`.
- Windows installer was installed and launched. Desktop acceptance covered character/scene text-to-image and image-to-image one-click prompts with live generated prompt output.
- Android arm64 APK was installed and launched on emulator `emulator-5554`; native layout screenshots captured at 320x740, 390x844, 402x874, 440x956, 844x390 landscape, and reduced 320x280; default restored to 390x844. Android generation functionality remains user-owned per project rules.

## Acceptance Evidence
- Windows: `.codex/acceptance-image/20261026-final-desktop-character-t2i-final.jpg`, `20261026-final-desktop-scene-t2i-prompt.jpg`, `20261026-final-desktop-character-i2i-result.jpg`, `20261026-final-desktop-scene-i2i-prompt-full.jpg`.
- Android: `.codex/acceptance-image/20261026-final-android-home-390x844.png`, `20261026-final-android-workbench-open-390x844.png`, `20261026-final-android-illustrations-roles-390x844.png`, `20261026-final-android-illustrations-scenes-390x844.png`, plus the matrix captures named `20261026-final-android-scenes-*`.

## Artifacts
- Windows portable EXE SHA-256: `AECCDB12B9FBBF78A36986A9695F0DC45849E59663A2CE76AF27FD245216C00D`.
- Windows NSIS installer SHA-256: `1ADD0B4D428599173310CBFE136E11A0190F029B2FAF1105AC61BBBC8AC1DB1C`.
- Installed Windows EXE SHA-256: `75FEBEA5F6EA16B6E76B0413A108154CA4E32FB3E5073A6986A737528CACCC01`.
- Android arm64 APK SHA-256: `5A7586AAD09A20ED3098A93934C6C2D98B5D43804FB98CCFD494F960E23620C1`.

## Blockers / Risks
- Existing unrelated Rust dead-code and linker warnings remain; release commands still pass.
- Android native functional generation was not run; layout and installed launch were verified, with generation left for the user's own device test.
- The full `npm.cmd --prefix apps/ui run test:unit` command was attempted but its two Node test runners did not release handles; those processes were stopped after the targeted illustration suite completed cleanly.

## Delivery
- Implementation commit `02b1bf5` (`feat: compose illustration rewrite context`) contains the source, contract, documentation, handoff, and Git notes changes.
- Pushed accepted commits `02b1bf5` and `47abc54` to `origin/main`.
