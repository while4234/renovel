# Project Handoff

Last updated: 2026-10-01 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: done for the PR-22 scope decision; ready for parent verification and the serial PR-23 handoff

## Current Goal

Keep first-release scope limited to Windows Web, Windows desktop, and Android. Record macOS, Linux, and iOS as deferred and remove iOS/macOS implementation from the PR-23/PR-24 prerequisite chain while preserving PR-21 Android evidence and the immutable PR-08–PR-21 history.

## Current Position

PR-22 continuation is documentation-only and has a scoped local commit ready. `a7c07a7f195609a493eaccac5b34ced00b6059d6` was the verified local/remote base. No runtime code, iOS source, `.codex/pr-pipeline/renovel-pr08-24*` manifest/state, dependency, push, merge, deployment, or history rewrite was performed.

## Recent Actions

- Updated `docs/rebuild-plan/PR_PLAN.md`, `SPEC.md`, and `ACCEPTANCE.md` with one release-gate matrix: Windows Web, Windows desktop, Android.
- Replaced the PR-22 card with the scope/deferral record; updated PR-23/PR-24 cards to require independent gate evidence and keep deferred platforms out of completion claims.
- Added `docs/pr/PR-22-report.md` with the 2026-10-01 scope decision, current Web/Desktop/Android evidence, preserved PR-21 limitations, and residual risks.
- Updated the plan README and requirements trace so the iOS row is a deferred scope record rather than an implementation gate.
- Preserved PR-21 Android report evidence: direct Gradle arm64 APK and emulator smoke pass; standard Tauri symlink step is `BLOCKED_PLATFORM`; UI-driven SAF/Keystore flows are not run.

## Changed / Relevant Files

- `docs/rebuild-plan/PR_PLAN.md`, `SPEC.md`, `ACCEPTANCE.md`: first-release matrix and dependency rules.
- `docs/rebuild-plan/prs/PR-22.md`, `PR-23.md`, `PR-24.md`: continuation cards and per-platform gates.
- `docs/pr/PR-22-report.md`: scoped report and evidence ledger.
- `docs/rebuild-plan/README.md`, `docs/audit/REQUIREMENTS_TRACE.md`: traceability scope wording.
- `docs/pr/PR-19-report.md`, `docs/pr/PR-20-report.md`, `docs/pr/PR-21-report.md`: prior evidence to preserve and cite.

## Validation

- `git diff --check` -> PASS after documentation edits.
- Platform scope/dependency scan -> PASS; only Windows Web/desktop/Android are release gates and macOS/Linux/iOS are explicit deferred rows.
- Runtime-change guard -> PASS; no `apps/`, `crates/`, `packages/`, or runtime config paths changed.
- Full Rust/UI/product suites -> not run; this continuation is documentation-only and reuses prior PR-19/20/21 evidence.

## Blockers / Risks

- Android standard Tauri CLI packaging still needs Windows Developer Mode or `SeCreateSymbolicLinkPrivilege`; direct Gradle packaging evidence is recorded in PR-21.
- Windows installer/signing, public Web deployment, Android UI-driven SAF/Keystore/lifecycle flows, and all deferred-platform builds remain unverified.
- PR-23 must run regression/performance/security checks on the three release-gate platforms; PR-24 must provide final artifacts, hashes, recovery instructions, and a truthful support matrix.

## Next Steps

1. Parent pipeline mechanically verifies this scoped docs commit and performs any authorized push.
2. Start PR-23 only after this commit is verified on the remote base; run required regression/performance/security checks for Windows Web, Windows desktop, and Android.
3. PR-24 then produces release artifacts and final traceability; keep macOS/Linux/iOS marked deferred until explicit scope reopens.

## Notes For Next Session

- Do not edit the immutable `.codex/pr-pipeline/renovel-pr08-24*` files to represent this continuation.
- A deferred platform is not a failed first-release gate, but its absence must remain visible as `deferred`/`NOT RUN`/`BLOCKED_PLATFORM`; never claim support from another platform's evidence.
- No secrets, tokens, cookies, credentials, real provider calls, or real novel content belong in docs, handoff, or reports.
