# Project Handoff

Last updated: 2026-10-08 10:20 +08:00
Project root: `D:\workspace\reNovel`
Branch: `main`
Status: complete

## Current goal

Fix project template switching so future summary/rewrite runs use the selected
template on Windows and Android, run a real V2 acceptance on `text2`, and
rebuild both release packages.

## Root cause and fix

- `SettingsService::execution_snapshot` previously overlaid the model and
  limits but left the immutable creation template in place after a template
  switch. New runs therefore continued using the old template.
- Snapshot template loading could fall back to mutable project settings, which
  could make historical runs change behavior after later settings edits.
- The fix overlays the saved template id/revision into each new execution
  snapshot, creates the selected template snapshot, freezes project-local
  template documents in `configJson`, and makes server loading prefer frozen
  data before legacy settings fallback.
- The legacy bridge now accepts and persists `templateId`/`templateRevision`
  for both desktop and Android callers.

## Real V2 acceptance

- Disposable clone of the user's `text2` source: 12/12 chapters summarized.
- V2 snapshot was confirmed with template revision 6 and the configured
  `gpt-5.6-sol` model.
- 20 adult scene candidates across 10 chapters were identified and approved;
  all 10 chapters completed real generation with replacement results.
- 8/10 generated windows contained anatomy terms and 6/10 contained explicit
  adult-action terms. Four windows were conservative, but the user requested
  no further retry; no retry loop or template change was added.
- Template-switch acceptance on the new native runtime passed old GPT -> V2;
  each switch produced the matching new template snapshot. The disposable
  clone was deleted; user projects were not changed.

## Packages

- Windows desktop: [renovel-native.exe](D:/workspace/reNovel/target/release/renovel-native.exe)
  SHA-256 `1465B9A47747DFC99C4E3F43BC9F5DB90E8958FCD0641F139F3B3C23C2566621`.
- Android arm64 release: [app-arm64-release.apk](D:/workspace/reNovel/apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk)
  SHA-256 `4C525F4221A40602AFE4C1086875F001B357171E0558BD2A3E385C420324F8A2`.
  APK Signature Scheme v2 verification passed.

## Validation

Passed: `cargo fmt --all -- --check`, runtime-core tests (78), server library
tests (28), UI typecheck, UI unit tests (58), `npm run build:ui`,
`npm run build:desktop`, `npm run build:android:release`, and `git diff --check`.

## Changed files

- `apps/server/src/lib.rs`
- `apps/ui/src/workbench-bridge.ts`
- `crates/application/src/settings.rs`
- `GIT_NOTES.md` and this handoff

Ignored `.codex/` diagnostics, source copies, runtime data, credentials, and
generated build intermediates remain unstaged.

## Blockers and next steps

No blockers remain. The running native acceptance server was stopped after
validation. The next user action is to install the two package artifacts and
switch templates in an existing project; a new run should use the selected
template while completed historical runs remain unchanged.
