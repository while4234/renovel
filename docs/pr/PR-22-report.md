# PR-22 · 第一版平台范围与 iOS 延期记录（延续）

Status: **completed locally; scoped documentation commit ready for parent mechanical verification**

Commit: see `git rev-parse HEAD` (the exact scoped commit is reported to the parent pipeline)

## Scope decision

On 2026-10-01 the user narrowed the first-release target to Windows Web (Windows browser), Windows desktop, and Android. This continuation records that decision and removes iOS/macOS from the PR-23/PR-24 prerequisite chain. The original `renovel-pr08-24` run/manifest and PR-08–PR-21 evidence remain immutable; the original iOS PR-22 implementation attempt was withdrawn and no iOS source is present.

This PR changes documentation/process scope only. It does not change runtime code, functional thresholds, platform implementations, immutable pipeline state, or the Android bridge. PR-23 and PR-24 must continue to use separate evidence for each release-gate platform and must keep deferred platforms visible.

## First-release platform matrix

| Platform | First-release role | Current verified evidence | Deferred or remaining evidence |
|---|---|---|---|
| Windows Web (Windows browser) | **Release gate** | PR-19 authenticated Axum/Web API, shared UI, loopback E2E, and secure session/CSRF/SSRF tests pass on the current Windows checkout. | Public TLS deployment and clean-environment end-to-end release evidence remain for PR-23/PR-24; no live provider call was used. |
| Windows desktop | **Release gate** | PR-20 Windows release build, launch/close/reopen, single-instance, directory safety, and Windows credential-manager round-trip smoke pass. | Tauri installer packaging/signing is not claimed; PR-24 must record final artifact and signing status. |
| Android | **Release gate** | PR-21 bridge/native checks, direct Gradle arm64 debug APK packaging, emulator install/launch, force-stop/relaunch, and trim-memory command smoke pass. | Standard Tauri CLI Android build remains `BLOCKED_PLATFORM` at Windows `jniLibs` symlink creation; SAF picker, Keystore round-trip, neutral novel UI flow, and lifecycle/recovery notices were not run through UI automation. |
| macOS / Linux | **Deferred** | PR-20 records unavailable runner/toolchain and no GUI/installer acceptance. | Not a first-release prerequisite; do not mark supported or passing. |
| iOS | **Deferred** | No iOS implementation, build, signing, simulator, or device acceptance is claimed. | Reopen scope explicitly before adding iOS source or making iOS a dependency. |

## Preserved history and dependencies

- Base verified before this docs change: `a7c07a7f195609a493eaccac5b34ced00b6059d6` (`origin/main` matched).
- PR-21 Android evidence remains in `docs/pr/PR-21-report.md`, including the valid icon/proc-macro/Kotlin/root-script repairs and the direct Gradle packaging workaround.
- `docs/rebuild-plan/PR_PLAN.md`, `SPEC.md`, `ACCEPTANCE.md`, `prs/PR-22.md`, `prs/PR-23.md`, and `prs/PR-24.md` now share the same release-gate/deferred matrix. PR-22 depends on PR-20/21 as a scope record; PR-23 continues after that record without an iOS prerequisite; PR-24 remains after PR-23.
- The immutable original manifest/state under `.codex/pr-pipeline/renovel-pr08-24*` was not edited.

## Validation

| Check | Result |
|---|---|
| `git diff --check` | PASS |
| Platform scope and dependency reference scan across `docs/rebuild-plan/{PR_PLAN.md,SPEC.md,ACCEPTANCE.md,prs/PR-22.md,prs/PR-23.md,prs/PR-24.md}` | PASS; Windows Web/desktop/Android are the only release gates, and macOS/Linux/iOS are explicitly deferred |
| Runtime-change guard (`git diff --name-only` reviewed) | PASS; no `apps/`, `crates/`, `packages/`, or runtime config files changed |
| `git status --short` before commit | PASS; only intentional documentation/process files staged for this PR |
| Full Rust/UI/product test suites | NOT RUN; this is a documentation-only scope decision and existing PR-19/20/21 evidence is preserved |

## Residual risks and next step

The Android standard Tauri wrapper still needs Windows Developer Mode or `SeCreateSymbolicLinkPrivilege` for its symlink step. Windows installer/signing, public Web deployment, and Android UI-driven SAF/Keystore/lifecycle flows remain follow-up evidence. PR-23 must run regression/performance/security checks on the three release-gate platforms; PR-24 must produce the final artifact, hash, recovery, and support matrix without turning deferred platforms into claims.

No secrets, tokens, cookies, credentials, real provider calls, or user novel content were added.
