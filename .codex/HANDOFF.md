# Project Handoff

Last updated: 2026-10-25 07:05 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done

## Current Goal
Deliver shared text/image model dropdown glass isolation and persistent cleanup shared by global image notices and project generation history. User confirmed Android manual tests pass and explicitly requested commit/push now.

## Current Position
- Final release l (20261025l/schema28) built Android first, Windows second; installed Windows tested first, then Android emulator. Current scoped fixes validated; implementation commit f906da1 pushed to origin/main. Final delivery documentation follows in a separate commit.
- Android: apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk, 36,678,962bytes, built2026-10-25 05:49, installed06:02. SHA256 7B54D165AFE33940F2B388558469ECEF1DEB43ED262D3814E76F8474A46CFE96; actual installed package matches.
- Windows: target/release/bundle/nsis/Renovel_0.1.0_x64-setup.exe, installed05:55. SHA256 D29C3FE45D52BAE2C43E20E0E7333E2C7F91D8E3FB8FA69BAFACE3304696AC40. Installed EXE191DB70A1DA00E40E225BC307C3FBD4E14897A8C767036EFAFE5095F5E375121.

## Recent Actions
- Picker retains complete original wallpaper at the same viewport coordinates under frosted glass, masking only underlying form text. Ancestor visualViewport, iframe borders/padding/scales share one coordinate conversion; Android IME is respected.
- Schema28 deletion markers atomically remove both public histories and exact unused prompt drafts; active/newer requests are guarded. Internal immutable attempts remain for idempotency/provenance, never publicly reloaded. Backup/sync preserve deletion intent.
- Installed fixture cleanup16->0 passed both platforms; unrelated30Windows/16Android records unchanged. Four assets, cover, primary portrait and one body insertion preserved, verified by real content GET/hash/decode. Public drafts/tasks13->0.
- Manual merge of low-frequency/no-portrait alias to target works on both; old scene alias uses target main portrait and alternate library.
- Final l Windows3 custom screenshots independently passed; Android8 raw ADB PNGs independently passed (text6, t2i2), actual keyboard gap8px. Real96text/64image catalog fetched; Windows all3 pickers and Android text/t2i searched/selected, unsaved editors closed.
- User confirmed Android manual success; stopped optional final i2i screenshot expansion. That pair is not claimed as captured/passed.
- Restored Android390x844/density160/originalcustom. Stopped task fixture server40944 and removed task-only ADB43443reverse/14551forward. No new model generation calls.

## Changed / Relevant Files
- apps/ui/src/illustrations/model-picker.tsx,model-editor.css and model-editor.test.mjs: scoped glass/viewport fix.
- apps/ui/src/illustrations/background-*,job-history.tsx,workspace.tsx,generation-panel.tsx: shared history cleanup UI.
- crates/storage/src/illustrations/history.rs,history_tests.rs; sync_package/history.rs; domain/application/server/contracts: durable deletion and compatibility.
- docs/illustration-acceptance.md,docs/illustration-contract.md,GIT_NOTES.md: release evidence, semantics and limits.
- Evidence/helpers/images/installers are ignored; local receipts at .codex/acceptance-image/20261025/.

## Validation
- Rust workspace434pass/1existingignored; HTTP21/storage116/sync11/skin25; no Rust changes since these gates.
- Final l full UI363pass/0skip (l-ui-tests-final.log); shared picker21/21; skin source9/9; typecheck/contracts92definitions35HTTP5bridge; fmt/diff passed.
- Installed functional checks174Windows/192Android; final j-k-l-fixture-upgrade-persistence-20261025-02.json125pass/0fail/0pending, including final l-integrity-after.json on both platforms.
- Original964chapter production data unchanged across23tables and text blobs: fingerprint e3636439af35aa0df5d31beef272cc13aceb38ceb2f5e3cf634f84ab9a7db501.
- Final raw visual reviews: windows/l-{text,t2i,i2i}-dropdown; android/l-text-dropdown-physical and l-t2i-dropdown-physical-v2. Previous j/k failures remain preserved; no invalid CDP Android screenshot counted.

## Blockers / Risks
- None for latest scoped fixes. Earlier full33style/new2.5 acceptance has independent open items in docs; do not imply this delivery completes that entire historical plan.
- Final l Android i2i specialized PNG pair was not collected after user requested immediate commit. Shared implementation/source and installed Windows coverage plus user Android success are separately documented.
- No global clear-all was run over unrelated user events; full-clear semantics covered in UI/HTTP tests. Native sync fixture used ADB TCP bridge, not physical Wi-Fi.
- Schema28 must not be opened by an old client that discards deletion markers. Preserve backups.

## Next Steps
1. No further work required for the latest picker/history fixes; review this delivery or use the final l packages.
2. For future full-plan work, read open evidence/limits in docs/illustration-acceptance.md before any new generation.

## Notes For Next Session
- Installed l versions are final; do not substitute previous j/k packages. Current apps remain installed. Android model/template edits from tests were not saved.
- Use actual ADB PNG and real wm geometry for Android visuals; CDP screenshots previously had compositor artifacts. Native Windows control through node_repl sky.
- New real image requests use provider-listed2.5 IDs only; output-size deviations are informational. No credentials, manuscript text or image bytes in Git.
