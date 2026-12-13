# RENovel project instructions

These rules apply to every source, UI, prompt, bridge, and build change in this
repository.

## Desktop, Android and Web feature parity

- Treat Windows desktop, Android and authenticated Web as supported product
  surfaces. A shared bundle or passing native tests does not establish Web
  parity. Every feature/version change must audit all three entry points,
  permissions, persistence, errors and results, and record any remaining gap.
- Keep novel import/splitting, model and prompt management, encrypted config
  import/export, default bindings, project processing, reading and exports in
  sync wherever the capability is platform independent. Do not silently hide a
  common feature behind a native-runtime check; implement its browser/server
  equivalent and test the same data contracts.
- Web updates are deployed by the server administrator. Do not show native
  package version, update-source, check/download/install-update controls in Web.
  Native-only OS integration (offline speech engines, Android foreground service,
  system installer and local-device LAN discovery) must be clearly identified
  with an appropriate Web alternative or an explicit limitation; never claim
  identical functionality based only on shared source code.
- For routine development and acceptance, test authenticated Web through the
  local address by default (loopback or the supported same-LAN profile). Use
  the public HTTPS origin only when the user explicitly requests a public Web
  check. When a public check is requested, include a mobile browser viewport,
  source upload/preview, configuration import, model/prompt persistence across
  a server restart, auth expiry/re-login, and downloads when affected. Record
  observed results separately from code-only comparison.
- User-authorized Web-only fixes may rebuild/deploy only the Web UI and server
  when native behavior and packages remain unchanged. Guard Web-specific flows
  explicitly and run native compatibility regressions. Changes to shared native
  behavior still require the native build/acceptance matrix below.
- A release is not complete until the corresponding Web build is deployed and
  verified, or a concrete Web deployment blocker is explicitly reported. Update
  the handoff/support matrix with all three platform results and exceptions.
- Web loading changes must document retention, revision validation, eviction,
  in-flight deduplication and mutation invalidation per feature. Verify repeated
  navigation with actual authenticated network requests, including images,
  chapter text, settings saves and background jobs. Keep Web transport/cache
  policy separate from native resource lifetimes; never retry a mutation just
  because a proxy interrupted its response. See `docs/deployment/web-loading.md`.
- Web task observation must refresh lightweight server state independently of
  provider calls and scheduler preparation. Preserve failure causes across
  navigation/devices, distinguish stale reads from task failures, acknowledge
  Start/Retry immediately, deduplicate pending commands, and stop observers on
  leave. Do not download a whole novel or unrelated rewrite checkpoints to
  prepare a single-chapter retry. Keep these Web lifetimes out of native UI.
- Start/Retry must reset the selected current-attempt failures across the Web
  observer and chapter controls, while preserving successful scene products and
  allocation checkpoints. Fence pre-reset reads so historical errors cannot
  overwrite pending work. Distinguish failed chapters from failed scenes; show
  scene ordinals/counts and the actual error cause instead of a generic failure.
  Keep retry budgets, queueing and scene reuse in the shared native/Web executor.
- Web-injected task panels, notices and error states must use the shared skin
  tokens. Verify day, night, system and light/dark custom glass modes, including
  theme switching while mounted. Check text contrast over bright/dark wallpaper;
  do not introduce a fixed dark fallback or a separate Web color palette.

### Web browser control preference

- Use the ChatGPT in-app browser (IAB) for Web development and testing by
  default, including in new Codex windows. Do not default to taking over the
  user's Chrome profile, native Chrome control, or a Playwright runtime.
- If the IAB is unauthenticated, automatically enter a management password only
  when the user explicitly provides it in the current conversation and
  authorizes login, or when an approved OS credential store supplies it. Do not
  pause for manual entry in those cases. Never guess, extract, or persist
  credentials in project files, memory files, command arguments, or test data.
- For this local Web deployment, the approved Windows Credential Manager target
  is `RENovel/WebAdmin`. Reuse its credential only for the local RENovel
  management login.

## Build and acceptance

### Web Workbench cache versioning and authentication

- The React host must build its `/workbench/index.html?v=...` URL from the current UI package version. Never hard-code a Workbench cache version. Keep a regression test that fails whenever the host URL stops tracking the package version; stale host shells can continue loading an older iframe even after the server and static files are replaced.
- Pipeline routing must use the current mode saved in that project's settings. A summary-run snapshot is immutable execution input and may still say `semi_automatic` after the project is changed to `automatic`; it must not decide which stages Start runs. Keep a regression where an old semi-automatic snapshot plus current automatic settings resumes at identification, and preserve each project's independent mode.
- Windows network tests must bind loopback and avoid mDNS/multicast discovery unless the test specifically validates those network capabilities. Cargo gives test executables changing hash-based paths, so broad firewall exceptions or `cfg!(test)` assumptions in a dependency crate can cause repeated Defender prompts. Keep LAN listeners and mDNS enabled only in production paths that need device pairing.
- For Web acceptance, use the active authenticated browser session when available. If login is required, use a management password only when the user supplies it in the current session and authorizes login, or the approved `RENovel/WebAdmin` Windows Credential Manager entry provides it. Automatically complete that local login without asking the user to type it. Never store plaintext passwords in `AGENTS.md`, source, Git notes, handoff files, command arguments, or test fixtures. Do not guess or extract credentials from project files or browser state.

### Same-LAN Web access

- The Windows standalone deployment keeps the public URL
  `https://renovel.top/` and the fixed same-LAN URL
  `http://192.168.1.8:8791/`. Preserve the LAN address and port across updates;
  the WLAN DHCP reservation must keep `192.168.1.8` available. Do not silently
  replace the saved URL when the interface address changes.
- After each deployment update, stop the owned services with
  `scripts/restart-web-deployment.ps1 -Action Stop`, copy the tested Web server
  and UI into the provisioned deployment, and run the script with `-Action Start`.
  The existing scheduled task supervises the API, fixed LAN gateway and public
  tunnel. Verify both URLs serve the current bundle and initialized login, and
  report any failing endpoint. For a restart without replacing artifacts use
  `-Action Restart`. Keep the Rust API loopback-only and both entries authenticated.
- The default source-checkout LAN profile is `scripts/start-web-lan.ps1`.
  It auto-detects the preferred LAN IPv4 address, serves the UI on
  `0.0.0.0:5173`, keeps the authenticated Rust API on `127.0.0.1:4317`, and
  sets the exact `RENOVEL_ALLOWED_ORIGIN` for the detected phone URL.
- The profile is started after `npm.cmd run build:rust` and is stopped with the
  same script using `-Action Stop`. It is the supported way to test a phone
  browser on the same private network; do not tell users to open
  `127.0.0.1` on the phone.
- LAN access is authenticated HTTP for a trusted private network. Public or
  untrusted deployment must use the HTTPS reverse-proxy path in
  `docs/deployment/web.md`. Do not disable Web authentication or expose the
  Rust API directly just to make phone access work.
- The native desktop/Android LAN sync feature and browser Web access are
  separate capabilities. A browser can use the Web UI over LAN, but it does
  not gain native device discovery or pairing.


- Classify every application logic or UI change by affected surface before
  building: Windows desktop, Android, authenticated Web, or shared/native
  contracts. Rebuild, install, and accept only the affected surfaces; when a
  change affects more than one surface, run those builds serially and record
  each result. A desktop-only change does not require an Android build, an
  Android-only change does not require a Windows build, and a Web-only change
  does not require either native package. Shared or generated assets consumed
  by multiple surfaces require all of those consumers to be rebuilt.
- Install and launch a freshly built artifact for every affected native
  surface. A source unit test, browser simulation, or static bundle check
  cannot replace the installed native UI check. For an affected Web surface,
  deploy the tested bundle to the authenticated Web origin and verify it there.
- UI changes require screenshots at the affected screens and states on every
  affected installed surface. Review layout, text, clipping, scrolling, and
  interaction state. Keep local screenshots and receipts under the ignored
  `.codex/acceptance-image/` tree, and record explicitly which platforms were
  excluded by the affected-surface classification.
- The desktop acceptance matrix covers `768x1024`, `960x640`, `1024x768`,
  `1280x800`, and `1440x900` CSS/window sizes. The Android matrix covers
  `320x740`, `390x844`, `402x874`, `440x956`, and `844x390` (landscape), with
  `390x844` restored as the default after testing. Reduced keyboard-height
  states such as `320x280` must be checked for dialogs that accept text.
- When a change touches responsive layout, capture the affected screens at the
  complete matrix on each affected installed target where the platform can
  expose that size. For Web, record the authenticated browser viewport. For
  native targets, record the actual physical screenshot size, CSS viewport,
  DPR, and Android safe-area inset; emulated browser screenshots alone do not
  count as native acceptance.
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

### Android emulator storage

- This project's Android emulator and app data must live on D: rather than the
  system drive. Use `D:\renovel-android\android-user` for
  `ANDROID_USER_HOME` and `D:\renovel-android\avd` for `ANDROID_AVD_HOME`.
- Before emulator testing, create those directories if needed and ensure the
  user environment variables point there:

  ```powershell
  New-Item -ItemType Directory -Force D:\renovel-android\android-user,D:\renovel-android\avd
  [Environment]::SetEnvironmentVariable('ANDROID_USER_HOME', 'D:\renovel-android\android-user', 'User')
  [Environment]::SetEnvironmentVariable('ANDROID_AVD_HOME', 'D:\renovel-android\avd', 'User')
  ```

- Do not recreate project AVDs under `C:\Users\<user>\.android\avd`; verify
  `ANDROID_USER_HOME` and `ANDROID_AVD_HOME` before creating or starting an
  emulator. The Android SDK/toolchain may remain wherever the active toolchain
  is installed; this rule covers emulator images, snapshots and app data.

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
  This is standing authorization to complete dual-source publication unless
  the user explicitly requests an unpublished/local-only build.
- **Desktop/Android application-code release rule:** If an update changes the
  Windows desktop application or its shared code/assets, use a higher release
  version, rebuild the signed production Windows installer/package, and publish
  it to both GitHub and Gitee. If an update changes the Android application or
  its shared code/assets, use a higher release version, rebuild the signed
  production Android APK, and publish it to both GitHub and Gitee. When shared
  code/assets affect both native surfaces, rebuild and publish both packages.
  A source push or Web deployment alone is not a complete native delivery. The
  only exceptions are pure documentation/rule/release-tooling changes and an
  explicitly authorized Web-only change proven not to alter native behavior or
  package contents; record the exception in `.codex/HANDOFF.md` and
  `GIT_NOTES.md` instead of silently skipping the affected package release.
- **Release-language rule:** User-visible native update notes in
  `docs/release/*.md`, `RELEASE_NOTES.md`, `latest.json` and
  `android-latest.json` must be written in Simplified Chinese. Keep only
  product names, version numbers, file names and unavoidable technical
  identifiers in their original form; do not ship English Markdown headings or
  bullet text as the update description.
- **Publish first, then finish checks (user instruction, 2026-10-30):** once
  production builds, native readiness and package/version/signature/hash checks
  pass, push the source and publish Windows/Android packages to both sources
  without waiting for lengthy full-suite or remote CI completion. Use
  `release:publish -- <receipt> --publish-before-ci` (plus the applicable Android
  acceptance flag). Record unfinished `checkCi` as `pending`, never `passed`.
  Continue full `check:ci` and exact-commit CI to completion after publication;
  known failed checks still block publication and must be repaired. If a later
  check exposes a shipped defect, fix and release a higher version, never
  overwrite stable attachments. Do not delay publication for cache cleanup.
- Release-tooling/rule/documentation-only changes do not require rebuilding
  unchanged application binaries. Run relevant tooling tests and repackage to
  bind the new source digest to the same verified native artifact hashes.
- Use a higher release version; never overwrite stable release attachments.
  Verify anonymous download hashes and stable update discovery on both sources
  after publication so phone users can detect, download, and install the new
  release through Settings -> App update. Record both release URLs, version,
  manifest/package verification, and any remaining phone-owned testing in
  `.codex/HANDOFF.md` and `GIT_NOTES.md`. Never publish emulator-only APKs.
- Keep generated packages, databases, screenshots, logs, and test fixtures out
  of Git unless a tracked source file explicitly requires them.

## GitHub authentication and push procedure

- Keep source delivery and CI inspection as separate operations. The verified source delivery command is `git push origin main`; do not treat a GitHub CLI API error as a failed Git push.
- On this Windows host, Git uses the configured credential helper while `gh` may also read `GITHUB_TOKEN` or `GH_TOKEN` from the process environment. A stale token can override the valid keyring login. Never print token values. Before any `gh` command, check only whether those variables are present, remove them from the current process, and remove stale user-scope entries when present:

  ```powershell
  Remove-Item Env:GITHUB_TOKEN,Env:GH_TOKEN -ErrorAction SilentlyContinue
  [Environment]::SetEnvironmentVariable('GITHUB_TOKEN', $null, 'User')
  [Environment]::SetEnvironmentVariable('GH_TOKEN', $null, 'User')
  gh auth switch --user while4234
  gh auth status
  ```

- Before pushing, verify `git status --short --branch` and `git ls-remote origin refs/heads/main`; after pushing, verify the remote hash with the same `git ls-remote` command. If `gh run list` returns 401 while `git push` succeeded, report an authentication-selection problem and rerun it in a process with both token variables removed.
- If the outer automation host re-injects a token into new shells, use a one-shot cleaned process for each `gh` call and keep the source push on the Git credential-helper path. Do not write credentials, tokens, or their values into `AGENTS.md`, `GIT_NOTES.md`, or `.codex/HANDOFF.md`.

## CI failure prevention

- Run `npm.cmd run check:ci` against the final intended source; under the
  publish-first policy it may finish after source push and package publication.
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

- After each acceptance batch completes, and before a native build when disk
  space is low, inspect `.codex/acceptance-image/` and remove regenerable build
  output so repeated iterations do not accumulate compiler caches.
  `target/release/` is the single retained local Windows runnable directory.
  Preserve `target/sherpa-onnx-prebuilt/` because native builds use it as an
  input. Remove other direct `target/` build directories and nested `target` or
  `*-target` directories under acceptance evidence.
- Remove copied compiler binaries and acceptance-only APKs outside official
  `packages/` or `releases/` directories. Acceptance database files under
  `.codex/acceptance-image/` are test snapshots and should be removed after the
  corresponding acceptance batch is complete.
- Keep the latest **three delivered build/version batches** of official
  packages, counting Windows and Android artifacts from the same delivery as
  one batch. Older builds that reuse a version number (historically `0.1.0`)
  are separate batches; do not keep every historical package merely because
  its version string is the same.
- Protect the active acceptance batch until it is complete, including any
  old/new pair still needed for upgrade verification. Within retained batches,
  prefer the final accepted packages over superseded rebuilds. Keep the full
  first offline-listening distribution when it is one of the retained batches.
- Remove only identified obsolete installers, APKs, portable binaries,
  distribution archives, and their generated installation copies. Keep small
  screenshots, hashes, receipts and logs as historical evidence. Do not delete
  source, signing keys, toolchains, `.renovel-data`, active user databases,
  credentials, listening models/progress, or another active task's files as
  part of this routine. Database snapshots inside completed acceptance batches
  are covered by the test-snapshot cleanup above.
- Inventory the candidates first, check that every resolved deletion target is
  inside this project's `target/` or `.codex/acceptance-image/`, and check that
  no running app uses a targeted installation. Use native PowerShell file
  operations or the repository cleanup tool with explicit containment checks;
  never broad-drive deletion. Record retained batches, reclaimed bytes and
  free disk space in the handoff.
- Preview with
  `powershell -File scripts/acceptance-cleanup.ps1 -PruneBuildOutputs -PruneAcceptanceDatabases -PruneLegacyBackups`,
  then review and run the same command with `-Apply`. The script keeps three
  official package batches and refuses cleanup of running installations or
  linked output directories. Its
  receipt is `cleanup-latest.json` in the ignored evidence directory. Protect
  an active upgrade baseline manually if it falls outside those three batches;
  do not delete it before its verification ends.

## Required release commands

### Offline listening packages

- 从 **1.0.0 起**，Windows 和 Android 的所有正式安装包及应用内更新包均使用轻量版本，不附带 AISHELL3、Kokoro 或其他语音模型权重。安装包保留完整语音运行库；需要听书的用户在软件内“音色与模型”自行选择、下载并安装模型。
- 首次启动不得自动下载模型；首次听书缺少模型时打开模型选择入口。不得因本地存在模型缓存、环境变量或缺少模型而改变正式包类型。完整包命令只用于明确要求的本地专项验证，不得进入稳定发布流程；发布校验必须拒绝带模型权重的包及模拟器专用包。
- 升级沿用原应用身份和签名。语音模型及听书进度保存在应用持久数据目录，不在安装目录或 WebView 缓存中；升级复用已有模型，不删除、覆盖或重复下载。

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

### Existing desktop build acceptance

- When `target/release/renovel-native.exe` has already been built and the user
  asks to package or publish, do not install the Windows installer into a new
  location solely for acceptance. Use the existing desktop build for any
  requested launch check, then package and publish the signed installer and
  other release artifacts directly. Record that no separate installer install
  was performed when the user explicitly requests this path.
- If the user explicitly authorizes publishing without a Windows installer or
  upgrade test, record `windowsUpgrade: not_run` and
  `windowsUpgradeSkipReason: user_requested_no_installer_install`. Pass
  `--allow-windows-upgrade-skip` to the publisher. Never record this waiver as
  a passed upgrade test. All remaining release checks still apply.
- If the user explicitly confirms desktop functional testing is sufficient and
  requests no repeated acceptance, record unperformed Android acceptance as
  `androidNative: not_run` with
  `androidAcceptanceSkipReason: user_confirmed_desktop_test_sufficient`, then
  pass `--allow-android-acceptance-skip`. Do not report Android acceptance as
  passed. Signed package, version, hash, source and CI checks remain required.

