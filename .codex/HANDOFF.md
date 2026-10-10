# Project Handoff

Last updated: 2026-10-10 14:20 +0800
Project root: `D:\workspace\reNovel`
Branch: `main`
Status: independent project role bindings implemented; desktop and Android artifacts rebuilt and manually accepted; commit/push pending

## Current Goal

让总结与改写在全局默认、工程创建向导和已有工程配置中都能分别选择模型与提示词模板，并在电脑端和 Android 端重新打包、真实验收后提交推送。

## Current Position

- `apps/ui/src/workbench-bridge.ts` persists four global default IDs, applies omitted defaults during project creation, exposes independent project settings, and repairs stale template revisions before settings are stored.
- `apps/ui/public/workbench/bridge.js` renders independent summary/rewrite controls in global prompt/model management, wizard steps, and project dialogs. Project template selectors submit their own current revision and selector-only saves preserve project prompt documents.
- `crates/application/src/wizard.rs` applies global defaults to cloned drafts before validation/creation and keeps the legacy `modelId`/`templateId` aliases for compatibility.
- `crates/application/src/settings.rs` canonicalizes stale project template revisions to the current readable revision when an old catalog or scoped sync left a missing revision reference.

## Validation

- `npm.cmd --prefix apps/ui run typecheck` passed.
- `npm.cmd --prefix apps/ui run test:unit` passed 84/84, including a project-role save/reload behavior test.
- `node --check apps/ui/public/workbench/bridge.js` passed.
- `cargo fmt --package runtime-core -- --check` passed.
- `cargo test -p runtime-core` passed: 81 unit tests, 3 `pr23_fault_matrix`, and 1 `pr24_release_flow`.
- Desktop release launched in the native Windows window; project configuration showed separate project model/template role controls. The user manually verified independent save/reload on desktop.
- Current Android arm64 release installed and launched on emulator `emulator-5554`; prompt management showed `新工程默认模板`. The user manually verified independent default model/template save/reload and project-level configuration on Android.
- Desktop artifact: `target/release/renovel-native.exe`, SHA-256 `F67D5F19D54A78B45F82247D77999C1B193949BF423F173E7527ECDF9AC5C4C5`, 24,188,928 bytes.
- Android artifact: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`, SHA-256 `A7AE5EC7CBDB4050721DA8039BE19A7261549CDAB855C233FC937648DFAAB5D0`, 30,482,674 bytes; APK Signature Scheme v2 verified.

## Next Steps

1. Stage only the feature source/tests, `GIT_NOTES.md`, and this handoff; leave unrelated dirty and untracked files untouched.
2. Commit with `fix: persist independent project role defaults`.
3. Push `main` to `origin`, verify `HEAD` equals `origin/main`, then record the final commit hash here and in `GIT_NOTES.md`.

## Risks

- The worktree contains unrelated pre-existing modifications in sync, storage, UI, and documentation files plus untracked `.codex` diagnostics and generated artifacts. Do not stage them.
- No credentials, API keys, cookies, raw novel text, or raw prompt content are recorded here.
