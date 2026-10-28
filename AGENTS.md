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

## Validation and delivery

- Run the relevant Rust, UI, contract, build, and release checks after the
  installed acceptance passes. Do not claim acceptance from tests alone.
- Update `.codex/HANDOFF.md` and `GIT_NOTES.md` with the final state, validation,
  artifact hashes, screenshots, and known limits. Never put credentials,
  cookies, tokens, or private runtime data in either file.
- After final acceptance, commit all intended source, documentation, and rule
  changes and push the accepted commits to `origin/main`. Do not force-push.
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

