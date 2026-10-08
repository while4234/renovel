# Project Handoff

Last updated: 2026-10-08 09:00 +08:00
Project root: `D:\workspace\reNovel`
Branch: `main`
Status: complete

## Current goal

Make chapter splitting reliable for the two supplied TXT novels, then rebuild
the Windows desktop and Android packages and perform a real project-creation
acceptance.

## Current position

The splitter changes are in `crates/text/src/split.rs` and are committed as
`8f75044` (`fix: improve novel chapter splitting`). Generated desktop and
Android release artifacts are present and the real acceptance passed against a
fresh local server/data directory.

## Split behavior verified

- `《夜行歌》（校对版全本+番外）作者：紫微流年.txt`: GB18030, 124 chapters,
  4 volumes, 133 nodes, no warnings, no confirmation gate.
- `飞越泡沫时代-斜线和弦.txt`: UTF-16 LE, 1338 chapters, 1 volume, 1472 nodes,
  confirmation required. Four warnings correctly identify source numbering
  anomalies around 954/965 and 1289/1291.
- Numeric-series auto detection requires a left-aligned sequential run. Indented
  numeric metadata and Chinese prose phrases such as `第一集`/`第二回` are not
  treated as chapter boundaries.
- Bracketed volume headings (`【...篇】`, `〖...部〗`, `《...卷》`) and titled
  `番外 ...` headings are retained as structured boundaries.

## Real acceptance

The one-off acceptance harness started the built server on a loopback port with
a fresh ignored data directory, uploaded both original files, confirmed each
split, validated and created each project, read `/api/projects/{id}/workspace`,
and submitted the same draft twice to verify idempotency. The harness, auth
database, and raw source cache were removed after the run. The resulting report
is in `.codex/real-acceptance-summary.json`; both workspace chapter counts
matched the preview counts.

## Packages

- Windows desktop: `target/release/renovel-native.exe`, SHA-256
  `D7AE62C8882D0A3C597C4E8CB3077DB281FEAFF29E89E71BC839106DF2CCE496`.
- Android arm64 release: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`,
  SHA-256 `AABFDF22AEA62436F0DADE4D86774D0002472B07A7FA8F569A105CE718728184`.
- Android APK v2 signing verification passed.

## Validation

Passed: `cargo test -p renovel-text` (28), `cargo test --workspace
--no-fail-fast`, UI unit tests (58), contracts, lint, typecheck,
`cargo fmt --all -- --check`, `git diff --check`, `npm run test:pr24-flow`,
`npm run build`, `npm run build:desktop`, `npm run build:android:release`, and
`npm run release:check -- --strict`.

## Changed files

- Tracked source: `crates/text/src/split.rs`.
- Tracking notes: `GIT_NOTES.md` and this handoff.
- `.codex/` acceptance scripts, reports, logs, databases, screenshots, and
  generated packages are ignored and must not be staged.

## Blockers and next steps

No blockers remain. Report the package paths and acceptance counts. Do not
stage user novels, runtime data, credentials, or unrelated pre-existing
`.codex/` artifacts.
