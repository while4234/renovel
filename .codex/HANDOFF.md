# Project Handoff

Last updated: 2026-10-28 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: done; 0.2.1 published and verified, user confirmed physical-phone update success

## Current Goal
Rename every template-facing 系统破甲 label to 系统提示, diagnose the phone ngrok image failure using the installed desktop default model, and publish the accepted update for the user's phone check.

## Current Position
Final production0.2.1 Windows/Android LITE packages are published to GitHub and Gitee. All8 attachments per source passed anonymous SHA256 checks; GitHub Windows/Android latest manifests resolve0.2.1 and Gitee stable discovery includesv0.2.1. The user confirmed successful physical-phone installation from0.2.0 to0.2.1; screenshots show the package downloaded and verified through Gitee. Source commitcd5463b241e1dac8cb88890f1a317da9abf55070 is on origin/main; exact CI passed https://github.com/while4234/renovel/actions/runs/40648348926. Final documentation checkpoint/CI are recorded in ignored delivery-final.json. SourceDigest remains1a7dc53f4e66ba621630ef6e2382c38aa987011df9598f1e4e92abf4d78c8509.

## Recent Actions
- Updated prompt management, project settings, new-project wizard, React editor/save notice and patch generators. Template bodies, model configuration and internal compatibility fields remain unchanged.
- Fixed the901-1100px project prompt-dialog collapse by matching its single-column breakpoint1100px. Final native screenshots and hit tests pass with no injected styles; both installed frontends match final source hashes.
- Exactly one benign adult-investigator portrait of 蓁蓁 generated through the installed Windows default model (openai-codex-oauth:gpt-image-2.5-sunburst): success in68seconds,1024x1536; retained after upgrades. Image is portrait-zhenzhen.png in the evidence root.
- Ngrok evidence includes successful GPT generation243s and590KiB Seedream edit156s, plus incomplete roughly4MiB reference uploads; upstream ClientDisconnect occurs during body/multipart reading. This supports upload-path interruption, not proof of the exact screenshot job or whether phone/tunnel/proxy caused it. No network/provider code was changed.
- Final builds were serial: Windows production, Android production, Windows size-acceptance config, Android emulator-ui. Production bytes/receipts restored to normal target paths after acceptance builds.
- Windows signed0.1.1 -> final0.2.1 install/restart passed. Android same-signer baseline downloaded/verified final production0.2.1, opened native confirmation, then cancel returned ready. Final emulator-ui0.2.1 restored for layout;390x844 default restored.
- Owned update test server8796, desktop debug9384 and Android forward9385/reverse8796 were closed. Production desktop reopened normally and its project page was observed; runtime-cleanup.json.
- Retention cleanup deleted6 old package/install files,145,818,754bytes, and retained latest3 batches. Previously denied3 files in20261028-app-update remain protected; never reroute that deletion.

## Changed / Relevant Files
- apps/ui/src/template-editor.tsx, App.tsx; workbench PromptManagement/ProjectEditDialog/Wizard assets and mobile.css; scripts/patch-legacy-{modes,prompts}.mjs; existing UI tests.
- Version manifests/locks are0.2.1; Android versionCode2001 and original signer.
- docs/release/0.2.1.md, docs/image-generation-troubleshooting.md and GIT_NOTES.md.
- Evidence root: .codex/acceptance-image/20261028-template-image-update (ignored). acceptance-receipt.json binds source/hashes/native/gates; artifacts/private/updates/0.2.1/local-receipt.json contains the public file allowlist.

## Validation
- check:ci passed: UI326/120 optional browser skips,skin26,Rust531/1 existing ignored/0failed,lint/typecheck/contracts/server+UI build. Skips are not native acceptance.
- release:check and release:package passed. Windows15 and Android18 final native captures cover all sizes, including320x280; all label hit tests/no-overflow checks passed. windows-matrix.json/android-matrix.json record actual screenshot/viewport/DPR/safe-area.
- Additional four-theme template-page review passed on both installed targets (windows-themes.json/android-themes.json). Original custom Windows and dark Android selections restored; temporary Android skin removed; debug forwarding removed. No source or published package changed.
- User phone report: first install attempt showed the durable-task guard, then the user confirmed “已经成功安装了没问题了”. No speculative recovery changes or replacement APK were made.
- Windows template position/content hash smoke passed, clean lifecycle and portrait retained. Before/after fingerprints match78 tables,3339 blobs,27 model files and2 listening files. sources-windows-upgrade-result.json, windows-functional.json, persistence-result.json.
- Android installer entry and cancel recovery passed; android-installer-confirmation.png and android-install-cancel.json. The user has now confirmed the real-phone0.2.0 ->0.2.1 update succeeded (Gitee shown in screenshots). Other phone business/speech functionality remains user-owned.
- SHA256 NSIS:af0999784db94dfac874c761840a13d5fbb21a858a962b157a171c2c659bde04; APK:1f6707110f9954aee9dd43b52423a6bf121861e1fc8345a3ecc5aa467b5cbf93; portable:43789aa826f9239b613f9e0c4c9910f42c40fedf8910ccc2a47bb4fe37a6f0b4.
- Emulator-only APK5476bdec89b68944e5c795195887c8ca22f65133db5c266c266ddc0cd762a1c1 is never distributed. Publisher checks production speech runtime, signatures and absence of test-source/emulator markers.

## Blockers / Risks
- Production Android speech runtime crashes under this x86 emulator's ARM translation. Authorized emulator-ui build supplies native non-speech layout/install-entry acceptance; do not repeat the production crash investigation.
- Phone screenshot's exact timed_out_after_send cannot be correlated to local desktop jobs. Model catalogue success does not prove reference upload or long generation success. No claim that the phone network problem is fixed.
- Some networks cannot reach GitHub reliably. Both public sources already work with existing local authorization; no new login is needed. Never print credentials.

## Next Steps
1. No replacement baseline is needed: the user confirmed the real-phone update succeeded. Initial installation showed the durable-task guard; the subsequent success resolved that report without code changes. Keep this distinct from an Android installer incompatibility.
2. For ngrok failures, compare a single small reference-image upload on stable networking with service logs; verify unknown previous results before resubmitting. The exact failing hop remains unconfirmed.
3. Future changes require a higher release version and the same serial builds/native acceptance/check:ci/clean commit/exact CI/publication gates. Never overwrite stable assets.

## Notes For Next Session
- Load .codex/toolchains/env.ps1 and prepend .codex/toolchains/node-v24.19.0-win-x64; CARGO_INCREMENTAL=0 for full tests. Native builds must remain serial. Clear inherited invalid GITHUB_TOKEN/GH_TOKEN only in network child processes; CLI keyring works.
- Public repositories: https://github.com/while4234/renovel-releases and https://gitee.com/RondleLiu/renovel-releases. Stable0.2.1 is published and verified on both sources. Do not downgrade/uninstall the user's phone.
- Current production app: evidence-root/installed-windows/renovel-native.exe, relaunched normally with no debug listener. Android emulator-5556 retains final UI build at390x844; no owned forwarding/test service remains. native.py/ui.py/native-matrix.py are ignored own-app development helpers, not user release contents.
- Keep screenshots/logs; clear only reviewed obsolete packages per AGENTS retention. Automatic approval previously rejected3 backup deletions with only “blocked by policy”; no files were deleted by that attempt and no alternate route is authorized.
