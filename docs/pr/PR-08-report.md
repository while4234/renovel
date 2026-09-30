# PR-08 report · 丰富拆分与同引擎预览

Status: completed locally; parent pipeline performs the authorized push.

## Change

- Added `renovel-text::split`, a Rust-only splitter used by preview and save. It scores built-in Chinese/English presets, parses Arabic/full-width/Chinese uppercase/English word/Roman numbering, volume hierarchy, same-line volume+chapter headers, prologue/extra/epilogue, and front/back matter.
- Added strict custom Rust regex validation. Invalid syntax, zero-length expressions, and look-around syntax return actionable errors; no JavaScript regex is used for validation.
- Preserved every byte of the UTF-8 working text in `DocumentNode` slices. `SplitPreview::reconstruct()` and the confirmed document are lossless and share the same parsed node list. Directory-like prefixes, duplicate titles/numbers, jumps, resets, and no-match whole-document confirmation are surfaced as warnings.
- Added cancellation checks and 50 MiB / 10,000 chapter / node limits. Web preview and confirm handlers run the splitter in `spawn_blocking` so large input does not occupy an async request worker.
- Added append-only storage schema 4 for source-bound `SplitRevision` snapshots. A source replacement clears the current split pointer while retaining prior revisions; stale preview hashes and CAS conflicts cannot publish against a new source.
- Added shared `SplitService`, Web routes (`/split/preview`, `/split/confirm`), native commands, and focused tests including 41 neutral golden cases, 50 MiB reconstruction, 10k chapters, custom-regex diagnostics, route parity, cancellation, stale previews, and storage rollback/idempotency.

## Validation evidence

All commands ran from `D:\workspace\reNovel`; Rust commands used `RENOVEL_RUST_TOOLCHAIN=stable-x86_64-pc-windows-msvc` through `node scripts/run-cargo.mjs`.

| Command | Exit | Result |
|---|---:|---|
| `node scripts/run-cargo.mjs fmt --all -- --check` | 0 | pass |
| `node scripts/run-cargo.mjs test --workspace --no-fail-fast` | 0 | pass; 16 text split tests, storage/application/server and prior workspace suites pass |
| `node scripts/run-cargo.mjs clippy --workspace --all-targets -- -D warnings` | 1 | unavailable: matching `cargo-clippy.exe` component is not installed |
| `npm.cmd run lint` | 0 | pass |
| `npm.cmd run typecheck` | 0 | pass |
| `npm.cmd run test:contracts` | 0 | pass |
| `npm.cmd run build` | 0 | pass (Rust server and Vite UI) |
| `npm.cmd run test:unit` | 0 | pass (workspace Rust plus UI unit tests) |
| `npm.cmd run test:e2e` | 0 | pass with explicit installed stable cargo path |

## Migration and rollback

Migration 4 adds `sources.current_split_revision*` and the append-only `split_revisions` table. Split node JSON is stored in the immutable blob store. To roll back behavior, keep the source revision and select an older split revision; source replacement resets the current pointer without deleting historical blobs.

## Risks and skipped checks

- Workspace clippy remains unverified until the matching Rust component is installed; this is an environment limitation, not a code failure.
- No paid provider, mobile simulator, or signed native release checks were requested or run. The splitter uses only neutral local fixtures.
- Directory detection intentionally requires user confirmation when a directory-like prefix is found; it does not claim a universal title grammar.

## Next dependency

PR-09 can consume the confirmed `SplitRevision` and `SplitService` contracts when building the project creation wizard.
