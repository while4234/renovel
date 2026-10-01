# Project Handoff

Last updated: 2026-10-01 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: completed; ready_for_review

## Current Goal

Close PR-24 release, documentation, recovery, support-boundary, and final
acceptance evidence for Windows Web, Windows desktop, and Android. Keep
macOS/Linux/iOS explicitly deferred.

## Current Position

PR-24 changes are complete and all available gates pass locally. The release
commit `063deb40adcbf8ac719d362b98a5569f3a4de5d3` is present on both `HEAD`
and `origin/main`; there is no pending feature commit, push, merge, publish,
or deployment. Release artifacts are generated below the ignored
`artifacts/private/` directory.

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

1. Parent may perform any remaining mechanical verification and authorized
   delivery; no feature or release artifact changes are pending.
2. Keep the deferred and NOT RUN boundaries in the PR-24 report when referring
   to release support.

## Notes For Next Session

- Dot-source `D:\workspace\reNovel\.codex\toolchains\env.ps1` before Rust,
  Android, or npm commands. Keep caches and toolchains under the repository.
- Release outputs are intentionally ignored; never add `artifacts/private/`,
  databases, blobs, auth files, provider keys, or novel text to Git.
