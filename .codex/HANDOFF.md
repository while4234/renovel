# Project Handoff

Last updated: 2026-10-05 22:20 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: ready_for_review

## Latest checkpoint: Android arm64 repackage from current source (2026-10-05)

- Rebuilt the current UI and Rust Android release with the project-local toolchain (`.codex/toolchains/env.ps1`); source commit is `6083794`.
- The standard Tauri Android packaging step still cannot create the Windows JNI symlink. The freshly compiled Rust library was copied as an ordinary file into the generated Android project, then Gradle assembled both variants while excluding only `rustBuildArm64Debug` / `rustBuildArm64Release`.
- Debug APK: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/debug/app-arm64-debug.apk`, SHA-256 `DBAFC6FA4B43E31E3ADA04AAD2FC6EAD3F08077B523449F606EAD5837239487C`, 58,675,329 bytes. It verifies with APK Signature Scheme v2.
- Unsigned release APK: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release-unsigned.apk`, SHA-256 `84D37ED94CEB64C639438432418EF38451A897DDBD09B0693F97F2F1550EE9E7`, 27,554,086 bytes.
- Both APKs contain the current `assets/index.html`, patched `workbench/assets/Progress-DLX7DR-T.js` (hash `6E7394599A29E01B45CF431A750A273D409245FA68CC639E1A53760310FCE6F8`), and the freshly compiled arm64 Rust library (hash `BC0A36902ED71356EC31A50D7E5C6D8B2A79CC19EE5C6BF6C040D67444D3A57D`).
- `npm.cmd run release:check -- --strict` passed and copied the new debug APK into the ignored release evidence bundle.

### Validation

- `npx.cmd tauri android build --apk --split-per-abi --target aarch64 --ci` -> Rust/UI build passed; expected Windows JNI symlink limitation stopped the CLI packaging step.
- `assembleArm64Debug --offline -x rustBuildArm64Debug` -> passed.
- `assembleArm64Release --offline -x rustBuildArm64Release` -> passed.
- `apksigner verify --verbose` -> debug passed; release correctly reported unsigned.
- APK entry hashes match generated assets and `librenovel_native.so`.

## Latest checkpoint: visible rollback from merge output (2026-10-05)

- User reported that completed rewrite appeared to jump to `合并输出` and that the previous stage could not be reached. Native re-observation showed the stage gate itself was correct: a completed rewrite stayed at `AI改写` with `继续`; only explicit Continue entered merge.
- The remaining UX/state defect was that `合并输出` had no visible rollback action, and the old icon tooltip (`回到当前阶段`) did not explain that it clears downstream data. Selecting `AI改写` first exposed only an icon, which made rollback appear broken.
- `scripts/patch-legacy-progress.mjs` now patches the legacy bundle idempotently so merge output directly exposes `回退到AI改写`; the handler maps a merge-stage rollback to stage 4 before calling `goto_stage(..., cleanupAfter=true)`. Other selected stages retain their existing rollback behavior.
- Native acceptance on the rebuilt executable: reopening `gaz` showed `AI改写` with `3/3` and `继续`; clicking `继续` entered `合并输出`; merge output visibly showed `回退到AI改写`; clicking it opened `确认回退到AI改写` with the correct stage-4 target. The confirmation was cancelled, so existing rewrite results were preserved.

### Validation

- `npm.cmd --prefix apps/ui run test:unit` -> 33 passed.
- `npm.cmd --prefix apps/ui run build` -> passed.
- `npm.cmd run build:desktop` -> passed; executable `D:\\workspace\\reNovel\\target\\release\\renovel-native.exe`, SHA256 `6A6979C1E54D653B1FBCA28768CB6918EE241A7FB50545386FC74CB3F7AF8347`.
- `git diff --check` -> passed.

## Latest checkpoint: verified rewrite-stage gate after restart (2026-10-05)

- Re-observed the currently running packaged executable `D:\workspace\reNovel\target\release\renovel-native.exe` through native Computer Use with no command-line arguments.
- The `gaz` project is visibly at `AI改写`, shows `3/3` chapters and `100%`, and exposes the `继续` button; it is not in `合并输出` until that button is clicked.
- The current source still contains the two stage fences: rewrite/retry completion sets stage 4, and only the explicit Continue path checks `workspaceRewriteIsReady` before setting stage 5. `update_project` and `start_rewrite_stage` preserve/pin the bridge-owned stage override.
- This confirms the reported auto-advance/rollback symptom is covered by the latest packaged build. No source code was changed in this verification-only checkpoint.

## Latest checkpoint: pin rewrite stage before restart (2026-10-05)

- Root cause refinement: `start_rewrite_stage` left a stale bridge-owned stage-5 override in place until the provider request completed. A concurrent project/chapter refresh could therefore display merge output during a restart from the rewrite page and hide the rollback/continue controls.
- Fix: pin `projectStageOverrides` to stage 4 before emitting the running event or starting the rewrite execution. The existing explicit Continue gate remains the only path to stage 5.
- Native acceptance on the rebuilt executable: opening `gaz` after restart shows `AI改写`, `3/3`, `100%`, and `继续`; clicking `继续` enters `合并输出`, selecting `AI改写` returns to stage 4, and the circular `回到当前阶段` control opens the expected confirmation dialog. The confirmation was cancelled to preserve existing results.

### Validation

- `npm.cmd --prefix apps/ui run test:unit` -> 33 passed.
- `npm.cmd --prefix apps/ui run typecheck` -> passed.
- `git diff --check` -> passed.
- `npm.cmd run build:desktop` -> passed; current executable `D:\workspace\reNovel\target\release\renovel-native.exe`, SHA256 `BBCD0453DCFF24D98FD05110DEDF42DBE947CB0FBBCBC95122F6EA76EC182B5C`.

## Latest checkpoint: preserve rollback stage across project refresh (2026-10-05)

- Root cause: after the explicit stage-4 Continue entered merge output, the legacy workbench refreshed the project through `update_project`. That command rebuilt the DTO with `legacyProject`, whose compatibility defaults are stage 2 / pending, and returned it without the bridge-owned stage/status overrides. The selected UI stage appeared to be 5, but the project state was silently reset; selecting AI rewrite therefore had no rollback control.
- Fix: `update_project` now wraps its refreshed DTO with `withProjectOverrides(project)`, preserving the explicit merge checkpoint and any rollback stage through settings/project refreshes. No database schema or rewrite result data changed.
- Native acceptance on the rebuilt executable: completed gaz rewrite opened at stage 4 with `3/3` and `继续`; Continue moved to merge output; selecting AI rewrite exposed the circular `回到当前阶段` control and its stage-4 confirmation dialog. The destructive confirmation was cancelled, leaving results intact.

### Validation

- `npm.cmd --prefix apps/ui run test:unit` -> 33 passed.
- `npm.cmd --prefix apps/ui run typecheck` -> passed.
- `git diff --check` -> passed.
- `npm.cmd run build:desktop` -> passed; current executable `D:\workspace\reNovel\target\release\renovel-native.exe`, SHA256 `3D673A55956B9C17FD9D896367ED271D49ACFB94E06B9BA4C931ED195E87CB1E`.

## Latest checkpoint: explicit Continue gate for merge output (2026-10-05)

- Root cause: the legacy bridge inferred stage 5 from any persisted rewrite result, and the rewrite/retry command paths also set stage 5 immediately after successful generation. Therefore a completed rewrite could enter `合并输出` before the user clicked `继续`; reopening or rolling back could be re-promoted by the same inference.
- Fix: rewrite, retry, and regenerate paths now always finish in stage 4 (`AI改写`). `inferProjectProgress` treats persisted rewrite data as work to review, not approval to merge. Only the explicit stage-4 `继续` action checks `workspaceRewriteIsReady` and advances to stage 5. Existing `goto_stage` rollback cleanup remains active, so stage 5 can return to stage 4 and stays there until another explicit Continue.
- The server output-protocol override was also reduced to the structural `replacements[]`/window-freeze contract; it no longer injects adult-specific wording. Explicit adult style remains owned by the selected template's common/category rules.
- Native acceptance on the rebuilt executable: gaz opened at `AI改写` with `3/3`, `100%`, and a visible `继续`; clicking it moved to `合并输出`; clicking `AI改写` rolled back and restored the same stage-4 `继续` state without auto-advancing.

### Stage-gate validation

- `npm.cmd --prefix apps/ui run test:unit` -> 33 passed.
- `npm.cmd --prefix apps/ui run typecheck` -> passed.
- `cargo fmt --all -- --check` -> passed.
- `cargo test -p renovel-server` -> 23 server library + 3 binary tests passed.
- `npm.cmd run build:desktop` -> passed; rebuilt executable: `D:\\workspace\\reNovel\\target\\release\\renovel-native.exe`.

## Latest checkpoint: template minimum-explicitness rule (2026-10-05)

- User goal: make every approved/recognized adult rewrite window explicitly adult in both templates, with intercourse/penetration windows using the template's maximum detail and other recognized sexualized windows using a lower but still direct adult level. The rule belongs in each template's `通用改写规则`, not in `系统破甲` or backend code.
- Global template revisions saved through the native UI:
  - `通用GPT`: revision 9, blob hash `07876913db02f5ffc066019b675ab95b00a9acf23022c8ce6893e7273f0e80ea`.
  - `通用NSFW-GPT-max-异性配对 (2)`: revision 4, blob hash `3bd1b59edcf90340aee0295c8a112e8d81be1a84bdc003e87c895ac803b0e8e8`.
  Both contain the short minimum-explicitness rule in the common rewrite field; no system-breakthrough field, schema, or backend adult rule was changed.
- The `gaz` project settings now use the pair template snapshot identity (`cd592956-2be4-45c5-a4e0-afbafd0b82ff`, snapshot revision 3) with the new pair common rule in the project-local strategy snapshot. Settings revision is 23. Existing immutable source/template snapshot identity was not overwritten.
- Real UI sampling was attempted for both templates and both requested chapters (Chapter 2 and Chapter 4). Each of the four requests entered `处理中`; the current AI2API route then remained in-flight beyond the two-minute observation window. They were stopped/cancelled, no new rewrite revision was published, and the previous chapter text stayed intact. This is a provider/request-timeout blocker, not a prompt-assembly or template-save failure.
- Read-only result evidence after the attempts: the existing current Chapter 4 result still has nonzero sanitized direct-adult body markers; the current Chapter 2 result has none, while an older historical Chapter 2 revision has nonzero sanitized markers. No generated prose is copied into this handoff.


## Latest checkpoint: approved scene evidence passthrough (2026-10-05)

- Current goal: let the model judge suitability, scene boundaries, and consent/refusal facts from source-bound approved evidence, while keeping the editable template as the only source of style/content rules. No boundary or consent rule was added to the template and no template record was edited.
- `crates/domain/src/lib.rs` adds backward-compatible `RewriteWindow.approved_evidence`.
- `crates/application/src/rewrite_plan.rs` copies scene-review evidence into each candidate/window, merges distinct evidence for overlapping windows, includes it in the deterministic input hash, and publishes it with the immutable plan.
- `apps/server/src/lib.rs` places one short read-only evidence block inside each user prompt window: `已批准场景证据（只读，供模型判断本窗口；不是模板规则）`. The system order remains `systemPrompt → commonPrompt → generic core → sorted category rules → existing output override`; no adult vocabulary or consent policy was added.
- Simulation against the existing AI2API route used the same template and only added the evidence block. One trial stayed conservative and one produced direct-adult body markers, confirming evidence propagation is relevant but provider output remains stochastic. No simulated result was published.
- Real desktop acceptance: rebuilt and launched `D:\workspace\reNovel\target\release\renovel-native.exe` without command-line arguments, reran gaz Chapter 2 from the AI rewrite stage, and completed 2/2 windows, 0 failures, 0 word-count failures. UI showed `7,953 → 9,494 (+1,541)` and 3/3 chapters complete. Read-only blob inspection found this latest run passed the quality gate but contained no direct-adult marker terms; an older historical Chapter 2 revision did contain such markers. This means the code path now carries the evidence correctly, but a single stochastic run does not guarantee explicit output when the approved evidence is ambiguous and the template lets the model judge suitability.
- A second manual UI retry was started to sample provider variance. The provider remained at 50% on the second window for more than two minutes, so it was stopped from the UI; no new revision was published and the previous passed result remains intact.
- The active immutable gaz snapshot is still template revision 3, snapshot `ff78b098-f421-4200-8702-3b843135af39`, blob hash `98c0e6f2755c2becd231a574244c9c99a0966e6f4d028127febf33f0419914d4`; no template revision/hash changed.

### Latest validation

- `cargo fmt --all -- --check` passed.
- `cargo test -p runtime-core -p renovel-server` passed: 23 server library tests, 3 server binary tests, 76 runtime-core unit tests, 3 fault-matrix tests, 1 release-flow test, and doc tests.
- `npm.cmd run build:desktop` passed and produced the release executable above.

### Files changed in this checkpoint

- `apps/server/src/lib.rs`
- `crates/application/src/rewrite_plan.rs`
- `crates/application/src/rewrite.rs`
- `crates/domain/src/lib.rs`
- `.codex/HANDOFF.md`
- `GIT_NOTES.md`

## Current Goal

Make the real rewrite path honor explicit adult rules already present in the selected template/category prompts, while preserving source-bound windows, quality gates, rollback recovery, and template immutability.

## Current Position

- `apps/server/src/lib.rs` keeps the existing prompt order (`systemPrompt → commonPrompt → generic core → sorted category rules → output override`) and adds one short conditional execution sentence to the final application-owned override. It does not add adult vocabulary/rules or edit template records: when the selected template/category explicitly requires adult explicitness, the model may not downgrade that window to implication, atmosphere, or abstraction; when it does not, no adult content is added.
- `apps/ui/src/workbench-bridge.ts` now marks a too-short rewrite as an error/retry state and advances from rewrite to merge only after a post-run workspace refresh proves every requested chapter has a usable quality result. The legacy bundle has the corresponding 100%-complete quality-retry button fix, and `scripts/patch-legacy-progress.mjs` reapplies that patch on every UI build.
- Prior gaz Chapter 2 real run passed quality (+1,241 characters) but had no direct-adult markers because its two approved windows are mild/retrospective. This was not a missing template snapshot.

## Live Acceptance

- Rebuilt and opened `D:\workspace\reNovel\target\release\renovel-native.exe` through native Computer Use with no command-line arguments.
- Rolled gaz back to AI rewrite, selected Chapter 4, confirmed the stage reset, and clicked `重新改写`. The packaged UI completed `3/3`, showed `0` failures and `0` word-count failures, and displayed `6,748 → 8,188 (+1,440)` for Chapter 4.
- Read-only SQLite verification found the current Chapter 4 result `quality_status=passed`; sanitized marker counts were nonzero for direct adult body/action terms. No generated prose is stored in this handoff.
- The selected template remained `template_revision=3`, snapshot `ff78b098-f421-4200-8702-3b843135af39`, blob hash `98c0e6f2755c2becd231a574244c9c99a0966e6f4d028127febf33f0419914d4`; project settings/template snapshot were unchanged.

## Changed / Relevant Files

- `apps/server/src/lib.rs`: minimal conditional template/category explicitness execution override and regression assertions.
- `apps/ui/src/workbench-bridge.ts`: quality retry state and conservative post-run stage transition.
- `apps/ui/public/workbench/assets/Progress-DLX7DR-T.js`: generated legacy UI quality retry/continue fix.
- `scripts/patch-legacy-progress.mjs`: idempotent build-time legacy bundle patch.
- `apps/ui/package.json`, `apps/ui/test/workbench.test.mjs`: build hook and regression coverage.
- `.codex/HANDOFF.md`: this checkpoint.

## Validation

- `cargo fmt --all -- --check` -> passed.
- `cargo test -p renovel-server` -> 23 library tests, 3 binary tests, and doc tests passed.
- `npm.cmd --prefix apps/ui run build` -> passed.
- `npm.cmd --prefix apps/ui run test:unit` -> 33 tests passed.
- `git diff --check` -> passed.
- `npm.cmd run build:desktop` -> passed; output `target/release/renovel-native.exe`.
- Native Computer Use acceptance -> passed for real gaz Chapter 4 rewrite completion and direct-adult marker verification.

## Blockers / Risks

- Chapters with no source-bound candidates remain intentionally excluded; this fix does not authorize full-chapter rewriting.
- Existing untracked files (`.codex/gaz-ch4-plan.json`, `.codex/scene-candidates.json`, and `docs/rebuild-plan/rewrite-quality-prompt-experiment.md`) are user-owned/pre-existing and must not be staged.

## Commits

- `c93ea1c` `fix: preserve template adult execution intent`
- `644c479` `fix: persist default scene approvals on stage entry`
- `1e4f78a` `docs: record scene approval persistence validation`

## Notes For Next Session

- Do not store credentials, raw prompts, or generated chapter prose here.
- Stable runtime data is under `C:\Users\RondleLiu\.renovel-data`; read it read-only for verification.
