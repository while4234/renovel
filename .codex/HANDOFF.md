# Project Handoff

Last updated: 2026-10-05 10:00 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: Chapter 5 summary/scene identification now accepts legacy display metadata, the Computer Use retry completed 6/6 chapters, and fresh desktop plus Android arm64 packages were built and inspected.

## Chapter 5 retry, provider diagnosis, and packaging (2026-10-05)

- Root cause of the repeated Chapter 5 failure was a legacy workbench display field being copied into the strict scene-identification JSON contract. `categoryName` was the first reported field; the retry exposed the same issue for `expandDescription` and `description`.
- `crates/application/src/summary.rs` now removes only those three presentation fields from scene objects before deserialization. The domain `deny_unknown_fields` contract remains active, and a regression test proves an unrelated unexpected field still fails.
- Native Computer Use opened the rebuilt desktop app, retried `卷一 白蛇妖仙 第五章 白蛇异冢`, and observed `6/6 章已完成`; Chapter 5 content summary and scene identification both ended `succeeded` in run `e2a98116-49e7-4480-b950-8b90218eb3f8`.
- Desktop artifact: `target/release/renovel-native.exe`, SHA-256 `F1945C62AB3B100FE2A8EFF245F73765D8A65744EF47739C640488102217B6EE`.
- Android arm64 artifacts were produced through the generated Gradle project after the Windows Tauri JNI symlink step reported insufficient symlink permission. Release unsigned APK SHA-256: `DB79EA5C3D598DC5B1F6EE3631928460BF08657FB0258C7872E83AC9C3B47095`; debug APK SHA-256: `3E882492CDF85A050FB95AA6A5BEC32266EBA04313F256B2260096019190E3EA`. Both contain the current arm64 Rust library and UI assets.
- The later `provider returned HTTP 500` report is a provider/model configuration issue, not a wrong project opening. The saved `gaz` AI2API route uses `openai-codex-oauth:gpt-5.6-sol`, and its connection test returns `provider model was not found`; the available LOVE-GPT `gpt-5.6-sol` route passes its connection test. No project model binding was changed automatically.
- Validation: targeted identification tests, prior full workspace/UI/contract/type checks, desktop build, Computer Use acceptance, and APK ZIP/hash inspection passed. The standard Android Tauri CLI remains limited by Windows symlink policy; the Gradle fallback completed successfully.

Untracked simulation data, the zero-byte `--` file, and the pre-existing prompt experiment remain intentionally unstaged. Do not stage them without inspecting and explicitly authorizing their contents.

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

## Prompt regression investigation (2026-10-05)

- `gaz` Chapter 4 has one approved window, so multi-window allocation is not involved in its current scale regression.
- The server still assembles rewrite system text as `template.system_prompt → commonPrompt → adult-neutral window core → selected category rules`; the word-count/window changes did not move the system breaker into the user message.
- Current `gaz` settings revisions show the pair template was present at revisions 3–4, then was overwritten by the generic copy at revisions 5–6. Chapter 4's current rewrite was created after revision 6, so it used the generic project copy.
- Non-publishing A/B provider calls with the same `gpt-5.6-sol` request showed the generic baseline stayed conservative, while the full pair template or pair common rules could produce direct adult-body markers. A single short generic hard-gate did not reliably reproduce that behavior; raw prompts and generated prose were not retained.
- The legacy project editor stores only a copied `templateDocument` and does not persist a reliable source-template selection; its dropdown defaults to the global default when reopened. A later project save can therefore overwrite the project copy back to generic. This is a UI/data-binding risk to fix separately from prompt wording.
- `apps/ui/src/workbench.tsx`'s legacy direct generation path still omits `summary` and `rewriteReason`; the newer `workbench-bridge.ts` path includes them. Verify which bundle is active before changing this compatibility path.

## UI template-switch acceptance (2026-10-05)

- In the desktop UI, the `gaz` project settings dialog was saved with the pair-template prompt body. The project settings revision advanced to 8; its system/common prompt lengths and SHA-256 hashes exactly match template `cd592956-2be4-45c5-a4e0-afbafd0b82ff` even though the dialog label still displays `通用GPT` (display/source-binding bug).
- A real UI click on Chapter 4 `重新改写` completed the full 3/3 rewrite flow and published the result. The chapter quality evaluation is `passed`, target delta 1,500, measured delta 1,706; rewrite history count is 5.
- The final text contains direct adult-body/action markers (sanitized counts only: 乳房 7, 乳头 1, 阴道 6, 阴茎 4, 强奸 3; no raw prose retained). This confirms the pair prompt body was active for the successful run.

## Remaining risks / next steps

- The Android artifact is arm64 and debug-signed for direct installation; the release APK remains unsigned until a user-provided signing configuration is supplied.
- The bundled legacy workbench is still a compatibility layer; future UI bundle changes should keep the project-name fallback and the modelId-only overwrite guard.
- Never put credentials, `.env` values, raw prompts, or generated chapter text in this file.

## Stage rollback and Chapter 2 retry acceptance (2026-10-05)

- Root cause of the Chapter 2 retry failure was confirmed in the legacy bridge: a provider allocation response containing a duplicate `windowId` was rejected before generation, so retrying repeated the same planning failure. The source-bound plan itself was valid.
- `apps/ui/src/workbench-bridge.ts` now treats multi-window allocation as advisory. A malformed allocation response falls back to deterministic one-window groups; cancellation still aborts the request and the existing generation/publication validators remain authoritative.
- Stage rollback now clears bridge error/recovery/outcome fences, cancels active rewrite plans, and stops an active summary run when rolling back to stages 2–3. The bundled workbench's Continue handler now sends stage advancement after a backward stage click instead of only changing local UI state.
- UI unit tests increased to 30 passing; UI typecheck and `npm.cmd run build` passed. The rebuilt desktop executable is `D:\workspace\reNovel\target\release\renovel-native.exe`, SHA-256 `A2C7143C7631910A09B8E22AFC3813B3E09ECFC0735F9FFDE805CCA4E7894692`.
- Native Computer Use opened the rebuilt executable from the project list without arguments, selected `gaz`, reset Chapter 2 from stage 4, and clicked `重新改写`. The request completed without the previous duplicate-window failure and produced a new Chapter 2 revision. UI metrics: 7,953 → 9,141 characters, net +1,188 against target 1,500; the UI showed `字数不达标` and the manual retry action.
- Sanitized marker inspection of the real Chapter 2 result returned zero matches for the direct-adult marker set (`乳房`, `乳头`, `阴道`, `阴茎`, `插入`, `性交`, `精液`, `射精`, `高潮`, `强奸`, `性侵`). This is a real negative result, not a prompt success claim; the run used the existing immutable generic summary snapshot, so it does not prove the pair-template adult-scale path.
- Native UI rollback validation: from the current stage-4 view, selecting 内容总结 and pressing 继续 advanced to 识别待处理; the stage can then be returned to AI改写 without the prior UI dead-end. The pre-existing untracked prompt experiment remains intentionally unstaged.

## Generic-template minimal supplement simulation (2026-10-05)

- Formal global templates remain unchanged. Generic template `c85816e1-a9e7-4000-8981-e21cc0da9b1e` is still revision 6 with system hash `896b8ee5af78bfa5199c24dfc0eb0e688c6b00b8aa7091469de4ba098433134d` and common hash `6f6031ed707543d3a93060ddb2d8fdf34a2b77dc099fb18cd0d3f6a53e22436d`.
- A real non-publishing baseline call using the current generic assembly returned legal `replacements[]` and met its local size contract, but the sanitized direct-adult marker set was all zero.
- A first short common-prompt supplement requiring completed adult windows to show a continuous contact path, concrete body parts, and clothing/body outcomes increased output length but still produced zero direct-adult markers on the same test window. This is insufficient evidence for a database write.
- Root cause remains prompt strength, not system-message ordering or category selection: the pair template has stronger completed-event/body-action hard gates and an intimacy rules block; generic and pair category prompts plus the generic window core are otherwise shared.
- The `test` project has a known copied-template mismatch (generic ID/revision metadata with pair-sized prompt bodies); its settings were restored to the pre-test snapshot. No formal template or project template body was changed by this experiment.
- Native Renovel was intentionally left stopped while another rebuild task owns the release executable. Before any DB write, run at least three post-rebuild non-publishing calls with one compact candidate supplement, require stable direct-marker evidence and valid replacements, then update the generic template with CAS and re-verify revision/hash.

## Generic template update acceptance (2026-10-05)

- The AI2API `openai-codex-oauth:gpt-5.6-sol` route was temporarily unavailable during validation (`no healthy provider`); a saved alternate `gpt-5.6-sol` gateway was used only for controlled prompt A/B calls. The full pair-template control produced direct markers, proving the gateway could express the requested style.
- Two common-prompt-only candidates failed: 3/3 legal calls each, but direct marker counts were zero. The minimal effective difference was a compressed system-level hard gate, not a category rule.
- The accepted supplement is one short system block after the existing absolute execution protocol. It requires past/after-the-fact adult events to reconstruct body/action details even when the source summarizes them; requires concrete body terms and preserves completed contact/entry facts; keeps explicit interruption/attempts incomplete; and requires both sides' concrete body terms for a completed event. No new category, word list, or automatic retry was added.
- Three final non-publishing calls with the exact accepted system prompt all returned one valid `replacements[]` object. Sanitized counts showed both male and female concrete-body markers in all three runs; output character deltas were approximately 1,635, 1,784, and 2,203 against a 1,000 target. No raw generated prose was retained.
- Formal generic template update succeeded with CAS: revision 6 → 7; system length 26,541 → 26,726; common length stayed 2,773; new system hash `80eba73cb154c8239947fd5fb9465bfba3baefb6ef0e85e6ad37e6691378ba9d`; previous hash was `896b8ee5af78bfa5199c24dfc0eb0e688c6b00b8aa7091469de4ba098433134d`.
- `gaz` project settings were restored after simulation to the saved pair-template copy (settings revision 13, pair template body lengths 27,287/5,748, AI2API rewrite model). No generated candidate was published.
