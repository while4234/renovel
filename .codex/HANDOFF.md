# Project Handoff

Last updated: 2026-10-10 20:30 +0800
Project root: `D:\workspace\reNovel`
Branch: `main`
Status: model identity fix implemented, tested on desktop and Android, commit pending push

## Current Goal

Allow different providers to register the same model ID when their custom display names differ, then package and verify the desktop and Android releases and push the accepted change.

## Current Position

- Storage schema version 15 migrates the old `UNIQUE(provider, model_id)` rule to a unique custom display name. The migration preserves model UUID references and gives legacy duplicate names deterministic suffixes.
- Server model creation and update return HTTP 409 with a clear conflict message when a custom display name is already used. The same model ID can now create independent rows for different providers or names.
- The legacy desktop/Android bridge creates independent rows instead of reusing a provider/model-ID match, updates by UUID, and only reuses an imported config when its display name matches exactly.

## Recent Actions

- Added storage migration and regression coverage for repeated provider/model-ID pairs and legacy databases.
- Added server API coverage for same model IDs across providers and duplicate custom-name rejection.
- Updated legacy workbench behavior and unit coverage.
- Rebuilt and smoke-tested the Windows executable and Android arm64 APK.

## Changed / Relevant Files

- `crates/storage/src/lib.rs`
- `apps/server/src/lib.rs`
- `apps/ui/src/workbench-bridge.ts`
- `apps/ui/test/workbench.test.mjs`
- `crates/application/tests/pr23_fault_matrix.rs`
- `crates/application/tests/pr24_release_flow.rs`

## Validation

- `cargo fmt --all -- --check` passed.
- `cargo test --workspace --offline` passed across the workspace.
- `npm.cmd --prefix apps/ui run typecheck` passed.
- `npm.cmd --prefix apps/ui run test:unit` passed: 84/84.
- `git diff --check` passed.
- Desktop release build passed; `target/release/renovel-native.exe` launched for a 5-second smoke test. SHA-256: `22F53C1691D79A4578E819DF27442E5EC9544D30FBFB00B9381FBEDE496C10BF`.
- Android arm64 release build passed; `apksigner verify --verbose --print-certs` passed with v2 enabled. APK SHA-256: `FEF94419F67F4F1E83834F20C8882A3BF8C4BFFE7D171120DCEF268E0DD539CB`. The APK installed and launched on emulator `emulator-5554` without fatal Android runtime errors.

## Blockers / Risks

- No blocker remains for the requested change.
- The worktree contains unrelated ignored diagnostics, generated artifacts, and earlier committed project work. Only the six files above plus this handoff and `GIT_NOTES.md` belong to the current fix.

## Next Steps

1. Stage only the current model identity fix and stewardship notes.
2. Commit and push `main` to `origin`.
3. Record the final commit hash in this handoff and `GIT_NOTES.md`.