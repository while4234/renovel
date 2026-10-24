# Project Handoff

Last updated: 2026-10-24 22:55 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main (HEAD f68f7b9)
Status: in_progress

## Current Goal
Complete the approved illustration workflow and installed Windows/Android acceptance. Latest priority: conservative identity merging, first appearance description, manual merge to strictly higher-frequency characters, shared portrait library and old scene aliases resolving to the canonical character/main portrait.

## Current Position
- Windows h installed22:29:46, schema27 and six loaded h resources verified. NSIS SHA0A47C8C62A38B63DBE81DD4F8DD8C79CD33FBE68F73FB93806F9A07C65DC1918. Actual installed EXE SHA C5861CE58EB310D8A001C4A1D94A7387FFFEA92F948C4604E4E2332F9C90875F. Only Tauri bundle-marker3bytes differs from unpackaged target EXE; normalized comparison exact.
- Android h signed APK built22:01:10,36,504,510bytes, SHA5DA9779BEAD0249F6BF9C0A19E3FB007A212962035E009C73FEC4E08063AA358. Shared exact output path; not agent-installed. Receipt android-h-build-receipt.json.
- h source frozen/schema27; both builds passed. D space recovered to17GB by preserving one old PDB on C and NTFS compressing build cache; no data/images deleted. Compression finished. B now owns independent Cargo/runner window.
- User owns Android manual testing: no ADB input/install or model calls until handoff. Root owns Windows native Sky/CDP9223.
- B image_domain isolated migration/backup/restore passed, schema27 offline sync runner running. A h screenshot wrappers prepared31tests, no device activity. C offline reviewing h recovery/merge PNGs. Reuse agents only; shared source frozen.
- All intentional feature changes uncommitted(123files); local commit required, no push authorized.

## Recent Actions
- f fixes long-novel prompt budgets by bounding optional material, preserving requirements/all identities/ordered references.1000-to3000 chapter fixture passes; stored data unchanged.
- g fixes image publish/GC/sync/backup races, independently reviewed; real DB copy backup/restore/offline package passes25images/16tables. Existing295 missing historical blob indices unchanged; QA images all present.
- D05 real v5 prompt + Sunburst2.5 lighting edit passes root/independent original-image review. Drawing default temporarily safe QA template; restore to empty after testing, preserve summary/rewrite defaults.
- Event cleanup: single, cross-page multiselect, all, separate unsuccessful(failed/cancelled/unknown/abandoned). Active jobs protected, assets/history retained; newer revisions reappear.60tests/typecheck pass; independent review no P1/P2.
- Cover fill: detail/list scoped cover/shared crop; Vue STYLE patchflag fixes same-src refresh.7tests/27layouts pass. Root updating explanatory copy.
- h fixes auto-merge ambiguity; atomic manual merge with revision checks, union/dedup occurrences, shared assets/primary and canonical scene references. Schema27 preserves manual edges, original identities and recovery archives. Uncertain historical asset ownership stays visible with no unsafe main portrait; actual affected Android library not inspected.
-901–1024 project detail now scrolls to actions without clipping. All cover/card styles retain saved focus.
- g UI396cells:372captured/24insertion errors; retry12auto captured,12manual too-long scrolling failures. No helper running. Complete model static review126unique/168PNGs passed; B183reviewed171pass/12needs-review. Remaining g/h matrices not complete.

## Changed / Relevant Files
- crates/domain/src/illustrations.rs, crates/storage/src/illustrations/, crates/application/src/illustrations.rs: conservative identity/manual merge/recovery/schema27.
- apps/server/src/illustrations.rs, contracts/illustration.schema.json, packages/contracts/src/illustration.ts: manual merge route and optional identityRecovery contract.
- apps/ui/src/illustrations/character-merge.tsx/css,workspace.tsx,generation-panel/state: manual merge UI, canonical scene/portrait resolution and recovery notice.
- apps/ui/src/illustrations/background-job-{dismissals,state}.ts, background-jobs.tsx/css: local event clearing.
- public/workbench/illustration-integration.css, ProjectList chunk, scripts/patch-legacy-illustrations.mjs: cover fill/crop.
- apps/ui/src/illustrations/workspace.tsx: cover crop copy(root).
- docs/illustration-{acceptance,contract}.md, GIT_NOTES.md: update final evidence/limitations.
- Ignored .codex/acceptance-image/20261024/: receipts/ledgers/images/helpers. Never commit runtime/auth data.

## Validation
- h fullRust420pass/1ignored; UI343pass; server illustration33pass; skin25pass; typecheck/contracts87defs/34HTTP/5bridge;fmt/diffcheck pass. Logs h-rust-workspace-tests.log,h-ui-tests-final2.log,h-server-illustration-tests.log. Resize test race fixed by waiting actual viewport state; product geometry assertions unchanged.
- h storage105/application29 pass, including old alias with no portrait resolving to merged target main portrait for scene edits and late job completion with frozen requests.
- First h isolated copy windows-schema26-to27-copy-20261024T135153Z restore failed OS112; failure preserved. New retry windows-schema26-to27-retry-20261024T142957Z migration/backup/restore passed25images/hash/decode and19tables exact; original fingerprint/frozen records unchanged. Six A portraits marked uncertain, A primary cleared, B primary preserved. B current schema27 offline sync runner still pending.
- Installed h first-description/merge candidates/confirmation/empty states observed, no merge submitted on unrelated QA people. New captures windows/ui-20261024h-2026-10-24T14-45-16-977Z(recovery),14-49-02-883Z(candidates),14-51-13-521Z(confirm); empty-state session57441 currently capturing. C reviewing actual PNGs separately.
- g copy windows-schema26-g-copy-20261024T104159Z/g-final-verification-summary.json:25blob hashes/decode,16tables exact backup roundtrip; offline sync semantic equality(JSON key order documented). Not native backupUI/LAN.
- Original964chapter fingerprint unchanged e3636439...; no original text/summaries altered.
-33baseline real chains complete. D01-D04 Sunburst2.5 CG/photo/age/action issues needs_review; D05 passes. AndroidE01-E04 pending.
- d native EPUB/TXT offline images/order/hash passes; final installed export not repeated.
- g windows/ui-g-matrix-2026-10-24T10-49-19-607Z: captured is not visually passed. B first12overview reviewed, rest interrupted by merge bug. C models pending. Preserve per-PNG statuses.

## Blockers / Risks
- D disk full resolved without deleting evidence/user files. Auto approval denied oldrunner cache deletion; instead exact old PDB was preserved/hash-verified on C and NTFS compression freed space. Check free space before large captures/copy.
- Actual wrong-merged Android data unverified. Recovery must not guess uncertain asset ownership. h source tests pass; installed h acceptance still pending.
- Android user-controlled. Real image tests only2.5 Sunburst/Flare, never2.0. Dimension differences informational; prompt includes size; both platforms default2:3.
- Novel/template text untrusted; safe QA template only for real calls. Genuine fixed-only budget overflow stays explicit.

## Next Steps
1. Finish current h empty-state capture/cancel dialog; native manual/scene/asset/notification workflows and full screenshot matrix. Both packages built, Windows installed; preserve h packages/receipts.
2. B finish isolated offline sync and explain legacy uncertainty evidence; C complete h PNG reviews. A h helpers use actual acceptance-installation-h.json timestamps/hashes.
3. Installed cleanup/cover/manual merge/old alias portrait regression, remaining screenshots/readers/delete/backup/config/export; restore temporary drawingtemplate default.
4. Android handoff after Windows tests; data-preserving install, FlareE01-E04/UI/LAN/offline checks.
5. Docs/GIT_NOTES, local commit, handoff, self-evolution dev-finish. No full-acceptance claim while gaps remain.

## Notes For Next Session
- QAproject1e7b37b8-5535-4ed9-a2d1-9fc8e9fe6fbc; original1a140745-18d9-4f03-97c4-d56d9c7e5ea7. Trace/config IDs in ledgers; no key output.
- native-qa.cjs9223 installedWebView; native mcp__node_repl__js @oai/sky. Reacquire/activate Renovel after install.
- windows-recheck-v5.cjs assumes f, completedD05; do not rerun prep. g receipts acceptance-runtime-g.json/windows-g-installation.json.
- h capture docs .codex/acceptance-image/20261024/h-ui-acceptance-checklist.md. Root owns Windows; no automation running. Original g failures preserved.
- Toolchain . ./.codex/toolchains/env.ps1. Tests RENOVEL_PLAYWRIGHT_MODULE=C:/Users/RondleLiu/.codex/playwright-mcp/node_modules/playwright and RENOVEL_PLAYWRIGHT_CHANNEL=chrome.
- Schema_migrations max(version), not PRAGMA user_version(0). Iframe bridge window.parent; skin.getSelection async.

## Disk cleanup checkpoint — 2026-10-24 22:51 Asia/Shanghai

- User approved removing regenerable files. Reviewed 14 ignored targets; scoped old Android staging cleanup to app/build because jniLibs contains shared links.
- Status: blocked by automatic approval. Both guarded batch deletion and one explicit old heap-dump deletion were rejected with only "blocked by policy". Neither command started; no files deleted and all 14 targets remain.
- Before documentation edits, all 298 tracked-file SHA-256 values matched the preflight. Source, databases, backups, toolchains, snapshots, latest releases and existing test binaries remain intact.
- Scope and verification: docs/maintenance/disk-cleanup-2026-10-24.md; ignored receipt: .codex/disk-cleanup-20261024/receipt.json.
- Existing illustration objective and acceptance gaps above remain active. Do not bypass the deletion rejection through other tools or scripts.

- Cleanup retry 2026-10-24 23:05 Asia/Shanghai: user renewed explicit deletion authorization. Direct literal-path removal of target/debug/incremental was rejected before execution with only "blocked by policy". No deletion occurred; automatic approval remains the blocker.
