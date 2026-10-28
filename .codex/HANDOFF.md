# Project Handoff

Last updated: 2026-10-28 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done;0.2.3 published and verified on GitHub and Gitee

## Current Goal
Deliver0.2.3 scene random-selection total cap, unlimited required characters with scene-level AND, probability ordering, and persistent project preferences.

## Current Position
Final signed production Windows and Android LITE0.2.3 packages are published to https://github.com/while4234/renovel-releases/releases/tag/v0.2.3 and https://gitee.com/RondleLiu/renovel-releases/releases/tag/v0.2.3. All8 attachments per source passed anonymous SHA256 verification; both GitHub latest manifests resolve0.2.3 and Gitee stable discovery includesv0.2.3. Implementation129d3316f8c769f2fa1cf268aa4bc4245f0b77be is on origin/main; exact CI passed https://github.com/while4234/renovel/actions/runs/40693739393. Final documentation checkpoint/CI is tracked in ignored delivery-final.json; runtime source remains unchanged.

## Recent Actions
- Total quota stops in chapter order and retains category priority/random sampling; role filters require all chosen roles in each scene without fallback.
- Native acceptance found keyboard-focus remount and real localStorage exhaustion; fixed row identity and added independent IndexedDB settings. Legacy values migrate; failed reads/writes preserve selection and can retry.
- All four native builds ran serially. Final frontend hash matches both installed targets; production Windows restored by signed baseline upgrade and Android production rebuilt after emulator UI.
- Windows total2+2+1, two-role/five-chapter example, cancel/reopen/manual adjustments and actual restart passed. No real image generation was started.
- Final Windows25/Android25 captures cover full size matrices, four themes,21 roles, native picker and low-height states. Android actual IME input visible; dismiss restores footer.
- Windows signed0.1.1 ->0.2.3 upgrade passed;78 tables/3343 blobs/27 models/2 listening files retained identical fingerprints. Android final APK installer confirmation and cancel passed; emulator UI/default390x844 restored.
- Owned test project/preferences removed; emulator original DB/themes restored; localhost debugging8796/9384/9385 and Android reverse removed; normal production desktop reopened and adbd non-root.
- Retention cleanup removed12 old app-update packages, reclaimed307760835bytes; latest3 batches retained, free51867541504bytes.

## Changed / Relevant Files
- apps/ui/src/illustrations/batch-selection.ts; random-selection-dialog.tsx; random-rule-storage.ts; two batch-selection UI/algorithm tests.
- Tracked illustrations.js, version manifests/locks, docs/release/0.2.3.md, GIT_NOTES.md, this handoff.
- .codex/acceptance-image/20261028-scene-random-limit: acceptance-receipt.json, validation-summary.json, native matrices, restart/integrity/upgrade receipts, runtime-cleanup.json and logs. Ignored private evidence only.
- artifacts/private/updates/0.2.3/local-receipt.json: exact8 public attachment allowlist and source digest; docs/app-updates.md publication workflow.

## Validation
- check:ci passed: UI330/126 optional browser skips, skin26, Rust531/1 existing ignored/0failed, lint/typecheck/contracts/server+UI build.
- Explicit algorithm12 + browser11 passed,0 skipped. Final server release build, release:check and release:package passed.
- SourceDigest a583338ba1e0dddc7ecf8c5b5f16fe262eec6c42d0de1407dd068739af5a3900.
- NSIS557aeb11f037f8e1ac360c761e03f54d2b3077fe75a33f85b11ab6bdaf928909; APK8058e503aef753729f75ec445bdf423bfa73bed4b96716ce8630973c233c8934; portableecf70e5dfc887569999af4ffb18b5ffc0bd534f422be02c2e1984a9700164f97.
- Windows installed/portable differ only in three-byte NSS/UNK bundle marker. Emulator-only APK519f7c259ebb97a587232f5bc2af124761074daac7150afa6d6d9472bd2294f1 must not be published.

## Blockers / Risks
- No delivery blocker. Known production Android ONNX startup issue on x86 emulator remains; emulator-ui validates non-speech native UI. Phone business/speech and physical upgrade acceptance remain user-owned.

## Next Steps
1. User can install0.2.3 from Settings -> App update using Gitee/GitHub/Auto; phone business/speech and physical upgrade remain user-owned.
2. Final documentation checkpoint and terminal CI result are in delivery-final.json.
3. Any further package fix requires a higher version; preserve signing identity and never publish emulator-only APKs.

## Notes For Next Session
- Load .codex/toolchains/env.ps1, prepend bundled node-v24.19.0-win-x64, set CARGO_INCREMENTAL=0. No builds remain necessary unless source changes.
- Prior0.1.1 updater test baseline packages were intentionally removed by retention after final upgrade passed. Do not rerun baseline tests unless rebuilt. Test fixture project no longer exists.
- Current installation remains under the retained management-spacing/installed-windows path; final0.2.3 production runs normally without debugging.
