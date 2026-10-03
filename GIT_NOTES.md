# Git Notes

## Repository Purpose

RENovel is a shared Rust core with Web and Tauri hosts for traceable novel text processing.

## Ignore And Secret Policy

Credentials, .env files, private keys, node_modules, Rust target, and generated build output stay untracked. Neutral fixtures only; no user novels or runtime credentials belong in Git.

The root `模板/` directory contains local user templates and is excluded by `/模板/` in `.gitignore`. Keep these files on disk; do not force-add them.

## Cross-platform functional-change policy

Any functional change must be implemented in the shared code or in both the
Windows and Android host paths, then validated and packaged for both platforms
before handoff. Record platform-specific blockers explicitly; do not describe a
release as ready when one of the two first-release platforms was not built.

## Current Baseline

- Standalone-workbench/model-preview feature commits `0a843ef`, `32a7d84`, `4d6f2f5`, and `6ddce69` are pushed to `origin/main`; the working tree is clean.
- Android acceptance: arm64 debug APK was packaged through direct Gradle, installed on `emulator-5554`, and exercised at `1080x2400` (20:9) across the project, model, and prompt routes.
- Validation for the mobile UI fix: UI lint/typecheck/build/unit/contracts and task diff checks pass; root Rust lint remains blocked by pre-existing formatting in `apps/server/src/lib.rs`.

- Native host startup fix committed as `fb8d2cc` (`fix: embed native UI and bypass web auth`). Tauri desktop builds run the UI build automatically and embed the Vite output; native desktop/Android hosts bypass the Web cookie authentication gate while Web remains authenticated.
- Windows portable desktop build verified at `target/release/renovel-native.exe`; direct Gradle Android arm64 debug APK was rebuilt after the UI build. Local model test configuration is kept in ignored root `test.txt` and must never be committed or printed.
- Validation for this change: UI typecheck, lint, unit tests, contract test, desktop Tauri build, native launch smoke, Android direct Gradle packaging, and `git diff --check` pass. The optional WiX/NSIS installer remains tool-dependent.

## Change Log

- 2026-10-03: Rebuilt the splitter-compatible Windows EXE and Android arm64 debug APK from the standalone reNovel workspace. The Android APK was installed and launched on `emulator-5554`; APK SHA-256 is FFD09A568F64FE29CBDD9C1395824201CF6072C97D789C06E8431E85F904CCBE, and Windows EXE SHA-256 is 2879A5285F85875AC61C781EB1B3A5137F500E838F5EB32AAF9D960752B6382D. No external project is a runtime dependency.

- 2026-10-03: The standalone RENovel workbench now presents Anthropic as `Custom (Anthropic Compatible)` while retaining the internal Anthropic Messages protocol. Model-list discovery and connection tests accept the current unsaved form through non-persistent preview endpoints, including temporary credential cleanup. The change is shared by Windows and Android; Windows EXE SHA-256 is `14CF993562CBABACD65943671BA3FE4973348C99D45C906165C1020D3332281C`, and Android arm64 debug APK SHA-256 is `7BA5611091543735C46DE892FE39E389C68389516E47846436E8436A10910FFB`. The standalone workbench uses the `workbench` paths; no external project is a runtime dependency. This feature is included in the pushed `origin/main` baseline.

- 2026-10-03: Completed standalone naming cleanup and splitter regression coverage for repeated source headings and source-site noise. `renovel-text` 25/25 tests and workspace formatter check pass; commit `32a7d84`, no push performed.

- 2026-10-03: Fixed the standalone reNovel Android layout. The mobile compatibility layer hides desktop window controls, reserves the system-safe top area, turns the collapsed sidebar into a labeled horizontal route bar, suppresses touch-sticky tooltips, and keeps management pages scrollable. Direct Gradle APK packaging and 20:9 emulator route acceptance passed. Feature commit: `86d6706`; no push performed.

- 2026-10-03: Recorded the user's explicit exclusion of the root `模板/` directory in `.gitignore`; application source changes are already committed locally. No template contents were staged and no push was performed.
- 2026-10-03: Pushed the local `main` source baseline through commit `d6ef89e` to `origin/main`; the root `模板/` directory remains local and ignored.
- 2026-10-03: Fixed desktop window movement when the standalone reNovel title bar is hosted in an iframe. Added a host-side drag strip and `native_window_start_dragging` command while keeping Android mobile-safe and preserving the three window controls. No push performed.
- 2026-10-02: Added explicit Anthropic Messages protocol support across the provider adapter, server model configuration, standalone reNovel model editor, and browser bridge. Anthropic requests preserve the template system channel and chapter/scene context message layout, while summary/rewrite clients bind to the immutable project model snapshot. Follow-up hardening validates Anthropic temperature/thinking limits, preserves protocol on edits, disambiguates bridge connection tests, refreshes the asset cache, and rebuilds desktop/Android artifacts. Live provider/UI calls remain for user acceptance.

- 2026-10-02: Scene review now merges overlapping half-open source ranges (unioning categories and evidence) while keeping adjacent/disjoint plot ranges independent; rewrite planning uses the same rule. Rewrite provider calls are awaitable and cancellable, with Stop cleanup and native Windows file-dialog verification. Workspace Rust/UI/Android validation passed; live provider completion and completed-rewrite export remain unverified.

- 2026-10-01: Native startup/package fix `fb8d2cc` adds embedded UI desktop build wiring, native auth-gate bypass, explicit native API-base errors, a regression test, and release documentation. Direct APK rebuild produced `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/debug/app-arm64-debug.apk`; no credentials or novel content were staged.

- 2026-10-01: `.github/workflows/ci.yml` now pins `ubuntu-24.04`, uses Node 24-compatible checkout/setup actions, and installs the Tauri WebKitGTK/GTK/glib development dependencies missing from the Ubuntu CI runner.

- PR-12 local commit (current `HEAD`): adds additive migration 9 for source-bound ApprovedSceneSet revisions and chapter-summary revision joins; deterministic paragraph/quote scene candidates and highlights; explicit approve/reject/category/range review with partial-review accumulation, overlap merging, source/split/regeneration invalidation, planning fences, HTTP routes, bulk review UI, and Rust/JSON/TypeScript contract parity. No push or deployment performed.
- PR-13 local commit (current HEAD): adds deterministic source-bound RewritePlan/window construction, overlap and exact-union handling, weighted integer budget allocation, rule/conflict and stale-snapshot validation, protected/read-only context and fixed facts, token feasibility checks, no-scene skip semantics, rewrite planning HTTP capability, and Rust/JSON/TypeScript contract parity. Also repairs inherited Rust 1.98 Clippy findings required by the workspace gate. No push or deployment performed.
- PR-14 local commit: adds strict bounded model replacements, source-bound PatchSet construction, reverse/streaming UTF-8 patch application, range/original hash/protected-range/structural checks, immutable split snapshot validation, additive migration 10 for append-only rewrite revisions/current pointers/window cache, atomic candidate publication with rollback and restore, duplicate/cancel/late/response-ID fences, Web publish/cancel routes, and Rust/JSON/TypeScript contract parity. No push or deployment performed.
- PR-15 local commit: adds the versioned grapheme/non-whitespace quality metric, net-delta/tolerance evaluation, disjoint technical and quality retry selectors, deficit allocation, bounded two-round quality repair, explicit regeneration/technical retry routes, source-bound candidate rebuilds, quality publication contracts, and focused neutral golden tests. No push or deployment performed.
- PR-16 local commit: adds the source-bound workspace read model, five-stage long-text workbench, virtual chapter/status tree, chapter-isolated review and rewrite flow, technical and quality retry lanes, current/history version stats, desktop split/mobile inline diff with changed-only and jump navigation, accessibility/responsive states, focused UI tests, and workspace route coverage. No push or deployment performed.
- PR-11 local commit: adds additive summary migration 8, independent summary and source-scene identification tasks, characters/keyEvents/plot schema validation, long-chapter chunk coverage and ordered merge, one format repair, failed-subtask-only retry, response classification, source paragraph/quote byte evidence, append-only history, regeneration rollback, HTTP controls, summary workspace UI and contract parity. No push or deployment performed.
- PR-10 local commit: adds durable automatic Run/Job/Attempt processing, leases/fences, limits/backoff, project lock, snapshot binding, cancellable workers, restart recovery, event replay, idempotent publication, Web routes and contract parity. No push or deployment performed.
- PR-09 local commit: adds persisted six-step project creation drafts, atomic immutable project snapshots, idempotent creation, staging cleanup, Web routes, and responsive wizard UI.
- PR-08 scoped commit: adds lossless preset/custom chapter splitting, preview/save parity, cancellation and resource limits, append-only split revisions, and Web/native boundaries.
- PR-07: adds lossless TXT decoding, source ingestion ports, immutable working/raw blobs, append-only source dependents, and host boundaries.
- PR-20 scoped commit: adds persistent Tauri app-data storage, loopback UI API transport with narrow Tauri-origin CORS, native directory selection/validation/opening and safe export routing, minimal event/window capabilities, process/OS single-instance locking, clean/unclean recovery markers, close confirmation events, native OS keyring commands with zeroization, bundle metadata, and Windows release/launch/reopen/single-instance evidence. No push or deployment performed.

## Rollback Notes

Schema migration 4 is additive and adds source-bound split revision pointers plus immutable node blobs. To roll back behavior, point a project at its prior source or split revision; retain historical blobs and revisions.
Schema migration 5 is additive and adds wizard drafts, hidden draft source staging, and immutable project snapshot rows. Failed creation transactions roll back all project/config rows; source, split and template blobs remain immutable.
Schema migration 6 is additive and adds scheduler tables and indexes. Migration 7 adds immutable run snapshot binding/hash, ordered job positions and the corresponding index. Stop/fence workers and mark active runs interrupted before rollback; retain successful pipeline result rows and blobs.
Schema migration 8 is additive and adds summary runs, ordered chapter tasks, append-only summary revisions, and per-stage attempts. Stop summary processing and retain the prior current revision if a new result fails; source and snapshot hashes keep evidence bound to the same immutable inputs.
Schema migration 9 is additive and adds append-only approved scene sets plus chapter-to-summary-revision joins. Source, split, and reviewed-chapter changes mark current sets stale while preserving history. To roll back behavior, explicitly append the desired same-source historical decisions as a new revision.
Schema migration 10 is additive and adds append-only rewrite candidate rows/current chapter pointers plus source-bound window replacement cache. To roll back behavior, restore a retained historical rewrite revision pointer; source and split revisions remain unchanged. Failed or duplicate blob publication is cleaned when no database reference exists.
Schema migration 12 is additive and adds append-only export snapshots bound to immutable source/split revisions. To roll back behavior, stop directory writes and re-render or retry from retained snapshots; source, split, rewrite, summary, and prior output rows remain untouched.

## Validation Notes

- Template import follow-up `200400e`: legacy V1 exports may omit `summaryTemplate`; the parser now treats it as an empty optional field, rejects explicit unsupported schema versions, and includes metadata-only external fixture/route contract checks. `RENOVEL_TEMPLATE_FIXTURE=D:\ainovel\novel\通用NSFW-GPT.json cargo test -p renovel-templates` passes 10/10. The contract script intentionally remains red until server CORS allows `x-file-name` for both native and Web preflight.

- PR-11 focused application/storage/server tests pass (19/23/9) and the full workspace Rust plus UI unit suite passes.
- `npm.cmd run lint`, `npm.cmd run typecheck`, `npm.cmd run test:contracts`, `npm.cmd run build`, and configured `CARGO` E2E pass.
- Required workspace clippy now passes with `-D warnings`; inherited text/storage/summary findings were repaired with behavior-preserving lint fixes needed for the PR-13 gate.
- Default E2E exits 1 because the repository script hardcodes unavailable `C:\Users\Hi\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\cargo.exe`; the installed Cargo override passes.
- PR-12 focused scene-review tests (8), full workspace Rust tests, UI checks, contract generation, production build, and configured E2E pass. Default E2E still exits 1 on the repository's unavailable hardcoded Cargo path. Workspace clippy still exits 1 on the pre-existing nine `crates/text` and two `crates/storage` warnings; no PR-12 warning was reported.
- PR-13 focused planner tests (7), full workspace Rust tests, UI checks, contract generation, production build, configured E2E, and workspace clippy pass. Default E2E still exits 1 on the repository's unavailable hardcoded Cargo path.
- PR-14 focused rewrite tests (7), focused storage publication test, full workspace Rust tests, UI checks, contract generation, production build, configured E2E, workspace clippy, and `git diff --check` pass. Default E2E still exits 1 on the repository's unavailable hardcoded Cargo path; the installed Cargo override passes.
- PR-16 focused workbench UI checks, workspace route test, full workspace Rust tests, UI lint/typecheck/contracts/build, workspace clippy, `git diff --check`, and configured E2E pass. Default E2E exits 1 on the repository's unavailable hardcoded Cargo path; the installed Cargo override passes. Responsive/accessibility evidence is recorded in `docs/pr/PR-16-report.md`.


- PR-17 local implementation: additive migration 11 for project Basic/AI/strategy/config copies and revisions, one shared project operation lock, derived invalidations, and reference-only global config; settings impact/CAS HTTP and Tauri boundaries; field dependency matrix; source replacement/re-split confirmations; active pipeline/summary/regeneration/rewrite lock lifecycle; stale quality outputs excluded from current reads; synchronized Rust/JSON/TypeScript contracts. Focused storage 28/28, runtime-core 52/52, server 11/11, workspace Rust, clippy, npm lint/typecheck/contracts/build/unit, configured E2E, and diff check pass. Default E2E exits 1 on the repository's unavailable C:\Users\Hi path; configured Cargo override passes. No push or deployment performed.
- PR-18 local implementation: additive migration 12 for source/split-bound immutable export snapshots; full original fallback and selected scope export; merged TXT, chapter ZIP, partial summary Markdown/JSON; same-scope statistics and hash checks; safe native-directory writes, conflict handling, browser destination wording, HTTP/Tauri/UI boundaries, and contract parity. Focused export tests 7/7, workspace Rust, clippy, npm lint/typecheck/contracts/build/unit, configured E2E, and diff check pass. Default E2E exits 1 on the repository's unavailable C:\Users\Hi path; configured Cargo override passes. No push or deployment performed.

- PR-19 local implementation: secure production Axum router with persistent Web storage and durable worker recovery; single-user Argon2id setup/login/session with CSRF and exact-origin checks; authenticated SSE replay and snapshot downloads; administrator-owned HTTPS/IPv4/IPv6/DNS/redirect SSRF policy; browser auth/CSRF request gate; deployment and rollback documentation. No push or deployment performed.
- PR-20 local implementation: native Tauri lifecycle and filesystem boundary described above; Windows current-platform smoke passes, macOS/Linux and installer tooling are recorded as unavailable. No push or deployment performed.
- PR-21 local implementation: Android host split, SAF content-URI bridge, bounded provider I/O, Android Keystore credential adapter, lifecycle/low-memory events, mobile-safe UI, remote-mode notice, mobile capability permissions, and Android setup documentation. Follow-up verification fixes add a valid PNG bundle icon, Android crate types and mobile entry placement, Kotlin credential response handling, and the root `tauri` npm script. `tauri android init`, native Android check, direct Gradle/Kotlin APK packaging, and emulator install/launch pass; the standard CLI symlink step is BLOCKED_PLATFORM. No push or deployment performed.
- PR-22 continuation (local scoped docs commit): first-release release gates are Windows Web, Windows desktop, and Android; macOS/Linux/iOS are explicitly deferred. PR-22 is a scope/dependency record only; original PR-08–PR-21 manifest/state remains immutable and PR-21 Android evidence is preserved. No runtime code or iOS source added; parent pipeline owns push and remote verification.
- PR-23 local scoped implementation: provider-free ten-chapter fault matrix (retry/network, delayed/late response fencing, duplicate publication, backup/restore/blob integrity, same-scope export arithmetic), fixture/byte-boundary/security/license/dependency regression script, p95 profile, portable Cargo resolution, and Windows Web/Desktop/Android evidence. No thresholds were changed; public deployment, installer/signing, Android UI SAF/Keystore, live-provider, real-hardware, and deferred-platform checks remain explicitly unverified or deferred.
- PR-23 validation: project-local fmt, clippy, full workspace tests, npm lint/typecheck/contracts/build/unit/e2e, `npm run test:pr23`, Windows native check, Android emulator install/launch/relaunch/trim smoke, and diff check all pass. No push, amend, merge, deployment, or history rewrite performed.

- PR-24 local scoped implementation: provider-free import→summary→review→rewrite→compare→selected-export acceptance test with hashes/statistics and backup/restore; ignored Windows Web/Desktop/Android artifact bundle with SHA-256 manifest; clean-start README; Web deployment placeholders; usage, migration, backup, and recovery manuals; release notes; truthful support matrix; and final requirements traceability. All available Rust/npm gates, Web E2E, release builds, and strict release check pass. Completed release commit: `063deb40adcbf8ac719d362b98a5569f3a4de5d3`; no feature push, amend, merge, deployment, or signing was performed by the PR-24 agent.

- PR-24 handoff correction (docs-only follow-up): synchronize `.codex/HANDOFF.md` and `GIT_NOTES.md` with the completed `HEAD`/`origin/main` baseline above; no feature, release, or artifact files changed.

## PR-24 Validation Notes

- `npm.cmd run release:check -- --strict` output is retained under ignored
  `artifacts/private/renovel-0.1.0/`; do not stage this directory.
- Windows Web/Desktop and direct Android APK evidence is local and scoped.
  Public HTTPS/DNS, live provider, signed installer, Android SAF/Keystore UI,
  real hardware, and macOS/Linux/iOS are not represented as passed evidence.
- `npm.cmd ci --ignore-scripts` passed after releasing a stale local Vite
  process; Node 24.15.0 emitted the repository's declared-engine warning
  (>=24.19.0). `npm audit --omit=dev` reports one high Vite 6.3.5 development
  server advisory; production release serves static assets and keeps Vite
  loopback-only, but dependency remediation remains follow-up work.

- 2026-10-02 follow-up acceptance and Android repackaging: latest Windows EXE `target/release/renovel-native.exe` (20,978,176 bytes, SHA-256 `6CC0E7CBB62E1E62B2260BADA7B83534C242A5BDFFBE6C1F41F94CB1DB22CA80`, file time 21:34:08 +08:00) was launched and its exact process path rechecked. Real native Windows UI selected `D:\ainovel\novel\test.txt` twice; A/B projects each previewed 10 chapters and created independent 0/10 projects. Latest-build AI2API model test success is captured in `artifacts/private/ui-evidence-20261002/model-test-success-final-build.png`.

- 2026-10-02 Android follow-up: `cargo check -p renovel-native --target aarch64-linux-android` passed with the project NDK toolchain. Direct generated-project Gradle `:app:assembleArm64Debug --rerun-tasks -x :app:rustBuildArm64Debug` passed; APK `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/debug/app-arm64-debug.apk` is 259,236,487 bytes with SHA-256 `D197B17565B06F8E5581977E2AC9AFCEA81169D55FBAFE28C060614260A633B7`. It installed and launched on `renovel-api37`/`emulator-5554`; force-stop/relaunch and RUNNING_LOW trim-memory smoke passed. The standard Tauri Windows symlink step remains privilege-limited; the direct Gradle APK is the delivered artifact.

- 2026-10-02 native UI evidence: a safe non-explicit fixture completed 10/10 summaries, showed localized scene markers, and exported a non-empty 10-chapter fallback TXT through the native Save dialog at `artifacts/private/final-ui-safe-fallback-20261002.txt` (6,499 bytes; SHA-256 `40E97C2C6C475ECAFC9CFBD4F90C880DCCC7711AE657A6589801585E12F97294`). The fallback smoke project was deleted through the UI and remained absent after the latest EXE restart. This fallback is not evidence of AI-rewritten chapters; the user separately reports a successful full rewrite/export run.

- 2026-10-02 source hardening: `apps/ui/src/workbench-bridge.ts` now avoids protocol rejection when the workbench model page omits protocol, scopes completed wizard draft ids to one creation, and keeps fresh chapter rewrite badges clear. `apps/native/src-tauri/src/lib.rs` gates desktop-only window methods out of mobile builds with explicit unsupported results. No push performed.


- 2026-10-03 rewrite failure diagnosis and final packaging: sanitized AI2API logs identified HTTP 200 with `stream has been aborted` and gateway `/v1/responses` 499 empty-body events, so the failure was an upstream aborted/incomplete completion misreported by the UI as invalid rewrite JSON, not a refusal. Provider parsing/retry and server JSON retry hardening landed in the working tree; provider tests 7/7 and summary tests 12/12 pass. The latest desktop EXE is `target/release/renovel-native.exe` (20,987,904 bytes, SHA-256 `F20F47C819857ED5DAB109875A38F43E9661EBE7B7B05803C133E1571016E4B8`, built 2026-10-03 01:33:11 +08:00). Native `@oai/sky` rechecked the real picker, 10-chapter preview, default `加料字数 1000`, deletion and restart persistence; evidence is under `artifacts/private/ui-evidence-20261002/`. The latest direct Android arm64 debug APK is `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/debug/app-arm64-debug.apk` (254,826,607 bytes, SHA-256 `CBF7D94D5B25C87B8B14B4309AEB22023F24CECBE2B1B78B3C0C3DB750739D3D`); emulator install/launch/relaunch/RUNNING_LOW smoke passed with no crash. No push performed.
- 2026-10-03: Fixed legacy workbench summary progression in `apps/ui/src/workbench-bridge.ts`: chapter-level summary/identification payload and status checks now gate stage completion, incomplete or failed chapters emit visible errors and keep the pipeline at stage 2/3, stale terminal runs are reprocessed, and `start_pipeline` no longer unconditionally advances to stage 4. Added a focused UI contract test. UI typecheck, 14 unit tests, production build, and diff checks passed. Commit `d5a3e80`; no push performed.
- 2026-10-03: Project creation no longer creates a global prompt template from wizard edits. The selected global document is copied into each project's `project_settings.strategyJson.templateDocument`; project reads, edits, invalidation, and runtime summary/rewrite loading use that copy. Server local-copy regression, workspace Clippy, Rust/UI tests, Windows desktop rebuild, direct Gradle Android arm64 APK rebuild, and strict release check pass. Commit `bd46d14`; no push. Final artifact hashes: Windows EXE `F8E3A916E4BFBAF5BC62D2DAB2A9AB7DA8088FAFD21490D5A886CDB54D26E228`; Android APK `E81C5BDB2C2699B846DB6D50D5F89138F7D49C3F095B1F4184A74358AC6DA2C4`.
