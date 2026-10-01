# Project Handoff

Last updated: 2026-10-01 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: ready_for_review

## Current Goal

Close PR-24 release, documentation, recovery, support-boundary, and final
acceptance evidence for Windows Web, Windows desktop, and Android. Keep
macOS/Linux/iOS explicitly deferred.

## Current Position

PR-24 changes are complete and all available gates pass locally. Release
artifacts are generated below the ignored `artifacts/private/` directory. One
scoped local commit remains to be created; do not push, amend, merge, publish,
or deploy from this handoff.

## Recent Actions

- Added the deterministic provider-free PR-24 flow test for import, lossless
  split, summary, source-evidence review, rewrite, comparison, selected
  export, hashes/statistics, and backup/restore.
- Added `scripts/pr24-release.mjs`, root release/flow commands, clean Windows
  README instructions, Web env/nginx placeholders, usage and
  migration/backup/recovery manuals, release notes, and support matrix.
- Updated `docs/audit/REQUIREMENTS_TRACE.md` with PR-24 closure evidence and
  explicit deferred platform boundaries.
- Generated the local ignored bundle at
  `artifacts/private/renovel-0.1.0/`; no credentials or user data are inside.

## Validation

- `cargo fmt --all -- --check` -> PASS.
- `cargo clippy --workspace --all-targets -- -D warnings` -> PASS.
- `cargo test --workspace --no-fail-fast` -> PASS, including PR-23 and PR-24
  integration tests and doc tests.
- `npm.cmd run lint`, `typecheck`, `test:contracts`, `build`, `test:unit`,
  `test:e2e`, `test:pr23`, and `test:pr24-flow` -> PASS.
- `cargo build --release -p renovel-server` and `cargo build --release
  -p renovel-native` -> PASS on Windows.
- `npm.cmd run release:check -- --strict` -> PASS; Web/Desktop/Android
  payload hashes and sizes recorded in `docs/pr/PR-24-report.md`.
- `npm.cmd ci --ignore-scripts` -> PASS after releasing a stale local Vite
  process; runner emitted Node 24.15 versus declared >=24.19 warning.
- `git diff --check` -> PASS.

## Blockers / Risks

- Public HTTPS/DNS deployment, live provider smoke, installer packaging and
  signing, Android SAF/Keystore UI, neutral Android UI flow, and real hardware
  were not run.
- Standard Tauri Android packaging remains `BLOCKED_PLATFORM` at Windows
  `jniLibs` symlink creation; direct Gradle arm64 APK evidence passes.
- macOS/Linux/iOS are DEFERRED and must never be called supported or passing.
- `npm audit --omit=dev` reports one high Vite 6.3.5 development-server
  advisory; production release serves built static files and keeps Vite local,
  but dependency remediation is a follow-up.

## Next Steps

1. Stage only the intentional PR-24 files and create one scoped local commit.
2. Report `git rev-parse HEAD`, changed files, validation outcomes, skipped
   checks, residual risks, and final worktree state to the parent pipeline.
3. Parent performs mechanical base verification and any authorized push.

## Notes For Next Session

- Dot-source `D:\workspace\reNovel\.codex\toolchains\env.ps1` before Rust,
  Android, or npm commands. Keep caches and toolchains under the repository.
- Release outputs are intentionally ignored; never add `artifacts/private/`,
  databases, blobs, auth files, provider keys, or novel text to Git.
