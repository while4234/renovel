# RENovel project instructions

These rules apply to every source, UI, prompt, bridge, and build change in this
repository.

## Build and acceptance

- Any logic or UI change must be rebuilt for both supported native targets. Run
  the Windows desktop build and the Android arm64 release build **serially**;
  both builds clean and repopulate `apps/ui/dist`.
- Install and launch both freshly built artifacts for UI acceptance. A source
  unit test, browser simulation, or static bundle check cannot replace the
  installed native UI check.
- UI changes require screenshots from both installed targets at the affected
  screens and states. Android layout confirmation is mandatory; review both
  platforms for layout, text, clipping, scrolling, and interaction state.
  Keep local screenshots and receipts under the ignored
  `.codex/acceptance-image/` tree.
- The desktop acceptance matrix covers `768x1024`, `960x640`, `1024x768`,
  `1280x800`, and `1440x900` CSS/window sizes. The Android matrix covers
  `320x740`, `390x844`, `402x874`, `440x956`, and `844x390` (landscape), with
  `390x844` restored as the default after testing. Reduced keyboard-height
  states such as `320x280` must be checked for dialogs that accept text.
- When a change touches responsive layout, capture the affected screens at the
  complete matrix on both installed targets where the platform can expose that
  size. Record the actual physical screenshot size, CSS viewport, DPR, and
  Android safe-area inset; emulated browser screenshots alone do not count as
  native acceptance.
- Functional acceptance is user-owned. The project-side functional smoke test
  is performed on the installed Windows desktop package only, including
  persistence/reopen or restart when relevant; an Android functional run is
  not required for acceptance. Record the observed desktop result and state
  clearly when Android functionality remains for the user's own test.
- The project-level build and acceptance requirements in
  `docs/skin-system.md`, `README.md`, and `docs/release/README.md` remain
  authoritative for the exact commands and release evidence.

### Android emulator acceptance (verified 2026-10-28)

- The production arm64 APK crashes before UI startup on this machine's x86_64
  API 35/37 emulator ARM translation, in `libonnxruntime.so` constructors.
  Reinstalling the same APK or repeating emulator resets does not fix it.
- For non-speech UI and Android-only bridge/permission/installer checks, use
  `npm.cmd run build:android:ui-acceptance` after loading the normal toolchain.
  This explicit `emulator-ui` Cargo feature removes Android speech-engine
  references; the native library no longer loads sherpa/ONNX at startup.
  It uses the same UI, bridge, package ID and Android signer. Install the APK
  from the usual arm64 release output into the emulator, then launch it.
- This is a **local acceptance build**, not a distributable package. It contains
  `RENOVEL_EMULATOR_UI_ONLY`; release checks reject it. Preserve a clearly named
  copy under the current acceptance batch, then rebuild the normal Android
  release before packaging/publishing. Do not replace real users' speech runtime
  or disable speech in production to accommodate the emulator.
- Capture the full Android size matrix from this installed emulator build,
  including actual screenshot/CSS viewport/DPR/safe-area values. Record the APK
  hash and the speech-disabled feature explicitly. It validates non-speech
  native UI and selected Android integration entry points; it does not prove
  the production speech runtime or physical-phone upgrade behavior.
- Functional business acceptance remains Windows-only on the project side;
  the user tests phone functions and speech. Test Android-specific entry points
  on the emulator only when the change requires them. If this documented build
  also fails to launch, keep one fresh failure log and use the user-authorized
  installed-desktop/browser Android viewport fallback. Record that fallback as
  emulation, never as native Android acceptance; do not repeatedly retry the
  known production ONNX crash or block Windows delivery on a phone connection.

## Validation and delivery

- Run the relevant Rust, UI, contract, build, and release checks after the
  installed acceptance passes. Do not claim acceptance from tests alone.
- Update `.codex/HANDOFF.md` and `GIT_NOTES.md` with the final state, validation,
  artifact hashes, screenshots, and known limits. Never put credentials,
  cookies, tokens, or private runtime data in either file.
- After final acceptance, commit all intended source, documentation, and rule
  changes and push the accepted commits to `origin/main`. Do not force-push.
- Every delivery with new native installation packages must also publish the
  accepted, signed production Windows and Android packages to **both GitHub
  and Gitee** using `docs/app-updates.md`. Source push alone is not delivery.
  This is standing authorization to complete dual-source publication after
  native acceptance, `check:ci`, release checks, and the exact pushed commit's
  CI pass, unless the user explicitly requests an unpublished/local-only build.
- Use a higher release version; never overwrite stable release attachments.
  Verify anonymous download hashes and stable update discovery on both sources
  after publication so phone users can detect, download, and install the new
  release through Settings -> App update. Record both release URLs, version,
  manifest/package verification, and any remaining phone-owned testing in
  `.codex/HANDOFF.md` and `GIT_NOTES.md`. Never publish emulator-only APKs.
- Keep generated packages, databases, screenshots, logs, and test fixtures out
  of Git unless a tracked source file explicitly requires them.

## CI failure prevention

- Before pushing, run `npm.cmd run check:ci` against the final intended source.
  It mirrors the CI gates: lint, typecheck, contract verification, the complete
  UI/skin/Rust unit suites, and the server/UI build. Native package acceptance
  and targeted regressions are additional checks, not substitutes for this gate.
- Do not push with known failing full-suite tests, including failures previously
  described as unrelated. Resolve the failure or report a concrete blocker;
  do not skip, weaken, or delete assertions merely to obtain a green result.
- Keep fast UI/skin checks before the Rust workspace tests so JavaScript fixture
  failures are discovered before a lengthy native compilation.
- Legacy JavaScript VM tests must load the production state declarations and
  all invoked helpers together. When catalogue invalidation changes, cover both
  text and image caches, their in-flight responses, and mounted selectors.
  On 2026-10-26, two repeated CI failures were caused by an outdated fixture
  omitting `imageModelGeneration` and the additional image-catalogue request.
- After pushing, inspect the CI run for the exact pushed commit until it reaches
  a terminal result. Report its URL and conclusion; a successful Git push alone
  is not a successful delivery. If CI fails, read the failing step and repair it.
- Keep `check:ci` aligned with `.github/workflows/ci.yml`. Record actual gate
  results and any skipped browser checks in the handoff; never claim skipped
  browser tests as passing native acceptance.

## Acceptance artifact retention

- At the end of each delivery, and before a native build when disk space is
  low, inspect `.codex/acceptance-image/` and clean obsolete package backups.
  Keep the latest **three delivered build/version batches**, counting Windows
  and Android artifacts from the same delivery as one batch. Older builds that
  reuse a version number (historically `0.1.0`) are separate batches; do not keep
  every historical package merely because its version string is the same.
- Protect the active acceptance batch until it is complete, including any
  old/new pair still needed for upgrade verification. Within retained batches,
  prefer the final accepted packages over superseded rebuilds. Keep the full
  first offline-listening distribution when it is one of the retained batches.
- Remove only identified obsolete installers, APKs, portable binaries,
  distribution archives, and their generated installation copies. Keep small
  screenshots, hashes, receipts and logs as historical evidence. Do not delete
  source, signing keys, toolchains, user databases, credentials, listening
  models/progress, or another active task's files as part of this routine.
- Inventory the candidates first, check that every resolved deletion target is
  inside this project's `.codex/acceptance-image/`, and check that no running app
  uses a targeted installation. Use native PowerShell file operations or a
  repository cleanup tool with explicit containment checks; never broad-drive
  deletion. Record retained batches, reclaimed bytes and free disk space in
  the handoff. This is a delivery/low-space maintenance rule, not a scheduled
  background task.
- Run `powershell -File scripts/acceptance-cleanup.ps1` to preview the retained
  batches and exact file list; after reviewing it, run the same command with
  `-Apply`. The script keeps three batches and refuses cleanup of a running
  acceptance installation. Its receipt is `cleanup-latest.json` in the ignored
  evidence directory. Protect an active upgrade baseline manually if it falls
  outside those three batches; do not delete it before its verification ends.

## Required release commands

### Offline listening packages

- The first offline-listening release includes the default AISHELL3 model. After that release, Windows and Android builds MUST default to lightweight packages without model weights. Build full packages only when the user explicitly requests them; missing local models are not authorization to change the variant.
- Both variants include the speech runtime and share application identity/signing keys. Voice models and listening progress live in persistent application data, outside installation directories and WebView caches. Upgrades reuse them without downloading or overwriting them. Optional Kokoro models are installed separately.

From a clean project checkout with `.codex/toolchains/env.ps1` loaded, run the
following in order:

```powershell
npm.cmd run build:desktop:installer
npm.cmd run build:android:release
npm.cmd run release:check
```

The desktop portable executable is `target/release/renovel-native.exe`; the
Android arm64 release APK is
`apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`.

