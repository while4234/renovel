# Project Handoff

Last updated: 2026-10-05 07:30 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: Independent summary/rewrite model roles are implemented, legacy settings persistence is guarded, and fresh desktop plus Android arm64 packages were built and validated.

## Current goal

Keep summary work (chapter summary, scene identification, and multi-scene budget allocation) independently configurable from final rewrite generation, without changing template records or losing existing project data.

## Implemented

- Project wizard/settings and execution snapshots persist `summaryModelId` and `rewriteModelId`; legacy `modelId` remains the rewrite alias/fallback.
- Summary and multi-window allocation resolve the summary role; `/api/rewrite/generate` resolves the rewrite role.
- Multi-window chapters use one allocation call and grouped rewrite calls; single-window chapters skip allocation. Publication remains source-bound and uses `replacements[]`.
- Legacy bundled workbench shows separate role selectors and enriches create/update payloads.
- A modelId-only legacy refresh/update no longer overwrites explicit role bindings.
- Role loading also resolves a project by the settings-dialog project name when the legacy iframe route has no project UUID.
- No adult-specific backend rule, template edit, schema migration, or automatic quality retry was added.

## Relevant files and commits

- `crates/domain/src/lib.rs`
- `crates/application/src/wizard.rs`
- `crates/application/src/settings.rs`
- `crates/storage/src/lib.rs`
- `apps/server/src/lib.rs`
- `apps/ui/src/App.tsx`
- `apps/ui/src/workbench-bridge.ts`
- `apps/ui/src/workbench.tsx`
- `apps/ui/public/workbench/bridge.js`
- `apps/ui/test/workbench.test.mjs`
- Role feature: commit `afd9b67`.
- Legacy persistence/UI compatibility: commit `4ba1e64`.

The pre-existing untracked `docs/rebuild-plan/rewrite-quality-prompt-experiment.md` is unrelated and must remain unstaged.

## Validation

- `cargo fmt --all -- --check` passed.
- `cargo check --workspace` passed.
- `cargo test --workspace --no-fail-fast` passed (all workspace, integration, and doc tests).
- `npm.cmd --prefix apps/ui run typecheck` passed.
- `npm.cmd --prefix apps/ui run test:unit` passed (29/29 after the final compatibility patch).
- `npm.cmd run test:contracts`, `npm.cmd run build`, and `npm.cmd run lint:ui` passed.
- Final desktop build passed: `D:\workspace\reNovel\target\release\renovel-native.exe`.
- Final EXE SHA-256: `DF3E61C30D38096BED7AC43165217B43D7278C21C9F49B969DF6F2A2AF3F76A3`; size 21,297,664 bytes; built 2026-10-04 18:40 +08:00.
- Android arm64 release compilation reached the generated Gradle project successfully; the standard Tauri CLI packaging step still cannot create Windows JNI symlinks, so the equivalent Gradle package uses ordinary copied `.so` files.
- Current-source Android arm64 debug APK: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/debug/app-arm64-debug.apk`, SHA-256 `B9769F693DADC5C5823DA2ED67CD93CDCC18615B3A6D91F2FD1705891EF240DD`, size 256,927,823 bytes.
- Current-source Android arm64 release APK (unsigned): `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release-unsigned.apk`, SHA-256 `3A87DFBE0507FCE33DBCE154CDB425C2906F2E4A080A0B5BB80334A9CE6AAA78`, size 27,375,736 bytes.
- APK inspection confirmed `lib/arm64-v8a/librenovel_native.so`, `assets/index.html`, `assets/workbench/index.html`, and `AndroidManifest.xml` are embedded. `npm.cmd run release:check -- --strict` copied the current debug APK into `artifacts/private/renovel-0.1.0/android/renovel-arm64.apk` and passed.

## Real acceptance evidence

- Test project settings revision 8 still binds distinct roles: summary model `AI2API`, rewrite model `GCLI`; this survived closing/reopening the desktop app.
- The final EXE UI, opened from the project list's Edit dialog, visibly shows the two distinct role selections.
- A fresh fourth-chapter request used the multi-window path: 3 allocation groups, 3 valid replacements, publication succeeded, quality `passed`, measured original 2,171, result 3,445, net delta 1,274 against target 1,000 (lower bound 900).
- The acceptance response contained 8 matches from a private adult-content marker set; raw generated prose is intentionally not recorded here.
- Chapter history retained prior revisions; the previous result remains available as a stale historical revision.
- Project template snapshot ID/revision remained unchanged during the rewrite.

## Remaining risks / next steps

- The Android artifact is arm64 and debug-signed for direct installation; the release APK remains unsigned until a user-provided signing configuration is supplied.
- The bundled legacy workbench is still a compatibility layer; future UI bundle changes should keep the project-name fallback and the modelId-only overwrite guard.
- Never put credentials, `.env` values, raw prompts, or generated chapter text in this file.
