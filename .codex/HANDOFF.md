# Project Handoff

Last updated: 2026-10-02 18:05 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: in_progress

## Current Goal

Finish the FleshOut-compatible desktop flow and Android parity: native file dialogs, split preview, incremental summary/scene/rewrite progress, cancellation/retry, template/model UI, project deletion, and export. Keep scene ranges source-bound so duplicate labels over one plot are merged while independent plot ranges remain separate.

## Current Position

The latest release desktop build launches the embedded FleshOut UI. Real Windows Computer Use verified the new-project screen and a real Windows file chooser, and earlier in this acceptance run verified uploaded TXT split preview, model/template configuration, project creation, incremental summary worker-pool progress, scene identification counts, rewrite active chapter titles, and stop/restart behavior. A live provider rewrite request did not return a revision during the short acceptance window and was stopped; no live rewrite result is claimed. The latest local feature commit adds explicit Anthropic Messages support and binds summary/rewrite clients to the immutable project model configuration snapshot.

## Recent Actions

- Scene review and rewrite planning now merge only overlapping half-open byte ranges from the same chapter; category IDs and evidence are unioned. Disjoint ranges, including adjacent ranges, remain separate.
- Added regression coverage for overlapping same-paragraph detections and disjoint plot ranges.
- Rewrite generation now awaits provider I/O without blocking a server worker, registers per-plan cancellation tokens, and lets Stop cancel transport plus late publication fences.
- Stopping clears running chapter outcomes; a second Start visibly re-enters the active pool.
- Rebuilt the Windows executable and arm64 Android debug APK after the final Rust/UI changes.
- Fixed current workspace clippy findings without weakening runtime behavior.
- Added Anthropic Messages protocol selection to the server model contract, bridge, primary model page, and recovered FleshOut model-management bundle. Direct Anthropic requests use `/v1/messages`, `x-api-key`, `anthropic-version`, top-level `system`, and user/assistant `messages`.
- Kept rewrite template/system rules in the protocol system channel and the complete chapter, summary, scene, window, and JSON output contract in the user message; summary and rewrite clients now read `modelConfigJson`/project snapshot configuration instead of a later mutable model record.

## Changed / Relevant Files

- `crates/application/src/scene_review.rs`: overlap-only scene merge and tests.
- `crates/application/src/rewrite_plan.rs`: overlap-only rewrite window merge and target allocation test.
- `crates/application/src/summary.rs`: worker-pool cleanup and clippy-safe flow.
- `apps/server/src/lib.rs`: async rewrite generation and cancellation registry.
- `apps/ui/src/fleshout-bridge.ts`: stop cleanup, chapter-level rewrite scheduling, native bridge.
- `apps/ui/src/*`, `apps/native/src-tauri/src/*`, `crates/storage/src/lib.rs`: existing UI, native, and persistence fixes from this feature window.
- `D:\workspace\reNovel\test.txt`: ignored local provider configuration; never print or stage.

## Validation

- `cargo fmt --all -- --check` and `git diff --check` -> pass.
- `cargo test --workspace` -> pass (all workspace tests, including 69 runtime-core, 15 server, 32 storage, and release-flow tests).
- `cargo clippy --workspace --all-targets -- -D warnings` -> pass.
- UI typecheck, lint, unit tests, and contract test -> pass (10 UI tests).
- `npm.cmd run build:desktop` -> pass; executable at `target/release/renovel-native.exe`.
- Direct Gradle `:app:assembleArm64Debug --rerun-tasks -x :app:rustBuildArm64Debug` -> pass; arm64 debug APK generated.
- Native Computer Use -> real Windows file chooser observed from the latest executable; summary/rewrite active-pool and stop screenshots observed.
- This turn: no tests, builds, UI actions, or live provider calls were run, per the user's explicit request; the Anthropic changes were statically inspected only.

## Blockers / Risks

- Live AI2API rewrite calls can exceed the short acceptance window; no rewritten chapter was claimed from this run. Provider timeout remains configured by the project model snapshot.
- Full export Save As acceptance should be rerun after a completed rewrite or with the original-only fallback; the prior flow has source-bound export tests but this live run stopped before a completed rewrite.
- Anthropic compatibility still needs the user's own connection and rewrite check against the selected Anthropic endpoint; no claim of live provider success is made here.
- Generated Android build output and the ignored local model config must stay out of Git.

## Next Steps

1. User tests the Anthropic model connection, summary, scene review, rewrite, and export flow after rebuilding the current executable.
2. Recheck template export Save As and project deletion with fresh Windows UI observations.
3. Keep the project snapshot protocol and context channel mapping stable when adding future provider adapters.

## Notes For Next Session

- Use `.codex\toolchains\env.ps1` before Rust/Android commands.
- For native UI, use `@oai/sky`; refresh window state before every element action.
- Do not expose raw prompts, novel text, credentials, or provider responses in reports.
