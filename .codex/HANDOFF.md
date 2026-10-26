# Project Handoff

Last updated: 2026-10-26 12:55 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: implementation complete; native acceptance complete; final Android and Windows artifacts rebuilt serially; commit 76773c7 pushed to origin/main.

## Current Goal

优化角色立绘与场景插画一键生成提示词。模板改写规则先进入上下文，用户补充随后追加；合并要求优先于剧情设定。图生图参考图只负责绑定角色的静态外貌，场景中的未绑定角色仍可描述外貌。表情由模型根据用途和改写规则处理：角色立绘默认沿用参考图表情，场景插画描述剧情/高优先级表情；模板或补充明确禁止时由模型省略该表情，不做固定字符串替换。

## Current Position

- `apps/server/src/illustration_prompts.rs` now injects a mode-specific expression policy into the model system prompt. It explicitly requires the model to preserve, modify, or omit expressions according to the prompt rules.
- Text-to-image keeps appearance requirements such as 韩国美女、精致妆容、皮肤白皙. Image-to-image omits face, facial features, face shape, hairstyle, skin tone, body shape, and reference clothing/action/background claims for reference-bound roles.
- Image-to-image scene prompts describe plot expressions even when a reference image is expressionless, while image-to-image character portraits keep the reference expression unless the high-priority requirements change it.
- UI guidance and prompt-source/contract documentation describe the same precedence and scope.
- Live desktop tests covered character and scene text-to-image/image-to-image prompts, including a scene rule that prohibited 害羞; the generated scene prompt kept the requested smile and omitted 害羞, while an unbound passerby retained its appearance description.

## Changed / Relevant Files

- `apps/server/src/illustration_prompts.rs`
- `apps/ui/src/illustrations/generation-panel.tsx`
- `apps/ui/src/illustrations/batch-generation.tsx`
- `docs/illustration-contract.md`
- `docs/illustration-prompt-sources.md`
- `.codex/HANDOFF.md`, `GIT_NOTES.md`

Other illustration batch/scene changes are present in the working tree from another process and remain unstaged.

## Validation

- `cargo fmt --all -- --check`: passed.
- `cargo test -p renovel-server --lib illustration_prompts -- --nocapture`: 17 passed.
- `cargo test -p renovel-server --lib illustration_tests -- --nocapture`: 28 passed.
- `cargo test -p runtime-core --lib illustrations -- --nocapture`: 35 passed.
- `npm.cmd --prefix apps/ui run typecheck`: passed.
- Targeted illustration UI suite: 50 passed, 24 skipped, 0 failed.
- Serial release build order: Android arm64 release first, then Windows desktop installer. Both completed; `npm.cmd run release:check` passed with `sourceWorktreeDirty: true` because unrelated work remains unstaged.
- Android APK was freshly installed/launched on `emulator-5554`; default viewport restored to 390x844. Native layout screenshots cover 320x740, 390x844, 402x874, 440x956, 844x390 landscape, and reduced 320x280. Android generation remains user-owned per project rules.
- Windows installer acceptance was completed by the user and the installed desktop flow was exercised for character/scene text-to-image and image-to-image prompts.
- The full UI unit command was not claimed; its two Node runners retained open handles in an earlier attempt. The targeted suite passed cleanly.

## Acceptance Evidence

- Windows prompt outputs: `.codex/acceptance-image/20261026-latest-installed-desktop-character-t2i.jpg`, `20261026-latest-installed-desktop-character-i2i.jpg`, `20261026-latest-installed-desktop-scene-t2i.jpg`, `20261026-latest-installed-desktop-scene-i2i.jpg`.
- Windows latest installed dialog: `.codex/acceptance-image/20261026-final2-windows-installed-scene-dialog.jpg`.
- Android latest launch: `.codex/acceptance-image/20261026-final2-android-launch-390x844.png`; the complete matrix and prior role/scene screenshots remain under `.codex/acceptance-image/`.

## Artifacts

- Android arm64 APK: 37,523,306 bytes, SHA-256 `DCA8A4AEA37B8038D37D8E8DA637676C01D60AAFCE9C326B761E2F401A1351AB`.
- Windows portable EXE: 30,712,832 bytes, SHA-256 `0A057F91B47D4AAB777FC13847CF52A5DD5E643E23B4F856F31104B6B5C989F7`.
- Windows MSI: 12,595,200 bytes, SHA-256 `559E62BABAA4C20162D708A54F312FCAA902D557D93F00746F56C2D26D90930A`.
- Windows NSIS installer: 8,179,237 bytes, SHA-256 `DED7C0E8817068E28E69AB1E9C1EE3F19F25D1A3F6FE27CC3A6B8BA7AD30C965`.
- The final NSIS payload was extracted to a separate test install and contained the freshly rebuilt desktop binary (payload SHA-256 `1E1D3F592424AB3F04EBC816D48899FAFC9D1632A17B8DB7AB2157C4C820C06A`).

## Blockers / Risks

- Existing unrelated Rust dead-code/linker warnings remain; release commands pass.
- Unrelated files from the other process are intentionally not staged.

## Next Steps

- Run `dev-finish`, stage only the files listed above, commit, push `main` to `origin`, then verify the clean intended commit and remote head while leaving the other process's edits unstaged.
