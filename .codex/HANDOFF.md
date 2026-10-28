# Project Handoff

Last updated: 2026-10-28 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done; 0.2.2 published and verified on GitHub and Gitee

## Current Goal
Fix mobile prompt-page alignment and cramped header padding, audit other pages, and deliver 0.2.2 through GitHub and Gitee in-app updates. Record dual-source publication as a standing AGENTS.md requirement.

## Current Position
Final production LITE0.2.2 is published to https://github.com/while4234/renovel-releases/releases/tag/v0.2.2 and https://gitee.com/RondleLiu/renovel-releases/releases/tag/v0.2.2. All8 attachments per source passed anonymous hashes; GitHub Windows/Android latest manifests resolve0.2.2 and Gitee stable discovery includesv0.2.2. Source commitb47e91af0580860fcfb876b6fcf89760aeedd65a is on origin/main and exact CI passed https://github.com/while4234/renovel/actions/runs/40657987618. Final documentation-checkpoint status is recorded in ignored delivery-final.json.

## Recent Actions
- Published both sources after local gates and exact-commit CI. Initial GitHub anonymous read hit ECONNRESET; the same resumable publication retry verified all files without replacing stable assets.
- Shared management gutters align configuration transfer, defaults and content. Prompt/model headers have card padding and compact layouts keep title/actions left aligned through 900px; model sidebar padding is consistent.
- Native acceptance found and fixed an existing 5vh modal margin that clipped the footer at 320x280. Wrapper padding now owns dialog margins.
- Audited projects, sync, settings and image-task panels; no matching edge-padding issue found. No provider, model, template body or business logic changed.
- AGENTS.md now requires every new native-package delivery to publish accepted signed production packages to both sources after local/remote gates, unless explicitly local-only.
- Final Windows/Android builds were serial. Windows acceptance installer differs only in minimum window size/resize permission; production restored. Android emulator-ui omits speech only for local acceptance; normal production APK rebuilt afterward.
- Windows signed 0.1.1 test baseline -> final 0.2.2 download/install/automatic restart passed. Final production search/clear, template selection, defaults toggle and typed new-template draft/cancel passed; nine templates and defaults retained identical fingerprints.
- Retention cleanup removed 18 obsolete offline-listening package/install files (893588605 bytes), preserving screenshots/logs and latest three batches: management-spacing, template-image-update, app-update. Free bytes afterward: 56401510400 (cleanup-latest.json).

## Changed / Relevant Files
- apps/ui/public/workbench/management.css and index.html: shared spacing, compact alignment, low-height dialog margin and cache version.
- AGENTS.md; version manifests/Cargo.lock/package-lock.json; docs/release/0.2.2.md; GIT_NOTES.md.
- Evidence: .codex/acceptance-image/20261028-management-spacing (ignored). acceptance-receipt.json and validation-summary.json bind exact source and package hashes. artifacts/private/updates/0.2.2/local-receipt.json is the public attachment allowlist.

## Validation
- check:ci passed: UI326 passed/120 optional browser skips, skin26, Rust531 passed/1 existing ignored/0 failed, lint/typecheck/contracts and server/UI build.
- Explicit management browser regression: 3 passed/0 skipped across full size matrix. Browser checks do not replace native acceptance.
- Final native Windows27 and Android27 captures: prompt/model five-size matrices, all four themes, 320x280 and390x844 new-template dialogs, and projects/sync/settings/image-task audits. Metrics record actual physical/CSS/DPR/safe-area; no injected prototype styles remain.
- Installed frontend management CSS matches final source on both targets. Production Windows installer payload differs from portable only by Tauri's three-byte NSS/UNK bundle marker; windows-production-equivalence.json.
- Android baseline verified the final production APK, opened system installer confirmation, cancel returned ready; final emulator UI build and390x844 restored. Phone business/speech and physical upgrade tests remain user-owned.
- release:check and release:package passed. Production SHA256: NSIS e5997acf875be7d6a99e0f796bb143c52c1ef7742c790fc430fba75427fe5d01; APK72c68a2fdec493d415c269cea869a4354a5f674e46f7852836cb89944720ff2b; portableea98238edaeb0c475474fe4470b91d2599c4cb8c2bb4a624b41958f6fa8f1496.
- SourceDigest40eba8191932be18b31f0a5c6ce3dd78010d189e3213f6c99762bba5d53992fa. Emulator-only APK0a471ff5c17db30ebd426d6392777c5463a27e886c0ea6707f8aeed8b6e5ec1b must not be published.

## Blockers / Risks
- No delivery blocker. Known production Android ONNX startup crash under x86 emulator ARM translation remains; emulator-ui validates non-speech native UI. Do not retry that known crash or ship disabled speech.
- Temporary test server8796, desktop debug9384 and emulator forward9385/reverse8796 were closed. Production desktop reopened normally and a fresh native window was observed; runtime-cleanup.json.

## Next Steps
1. User checks Settings -> App update on the phone, chooses Gitee/GitHub/Auto, and installs0.2.2. Real-phone business/speech acceptance remains user-owned.
2. Final documentation checkpoint/CI is recorded in delivery-final.json; runtime source digest and accepted packages are unchanged.
3. Future native deliveries must use a higher version and follow the now-explicit dual-source AGENTS publication rule.

## Notes For Next Session
- Load .codex/toolchains/env.ps1, prepend bundled node-v24.19.0-win-x64 and set CARGO_INCREMENTAL=0. Builds must remain serial; final production artifacts are already restored at normal paths.
- Stable0.2.1 was previously verified on both sources; user confirmed physical phone0.2.0 ->0.2.1 installation. Never downgrade the phone or overwrite stable assets.
- Clean native closure must finish before starting an installer. Use /S /UPDATE for repeated same-version acceptance installs; check installer exit and final frontend bytes. Wait for Android WebView readiness and asynchronous install-cancel state.
