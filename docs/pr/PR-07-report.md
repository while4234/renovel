# PR-07 report — TXT ingestion, encoding, and source revisions

Status: **verified locally; ready for parent mechanical verification**

Scope: TXT byte ownership, lossless decoding, immutable raw/working blobs, append-only source revisions, stale dependent isolation, and shared native/Web host boundaries.

## Changes

- Added `renovel-text` with strict UTF-8/BOM, GB18030, Big5, and UTF-16 LE/BE detection and explicit selection. It returns a preview for malformed/ambiguous input, keeps a SHA-256 of the untouched bytes, and never trims, changes line endings, or applies Unicode normalization.
- Added the shared `SourceIngestionService` and `InputFilePort`. Browser uploads and native picker reads become owned bytes; no URI or local path is persisted. Both host boundaries call the same decode and revision use case.
- Added storage migration 3. A source revision now retains separate raw and UTF-8 working blobs. Source-dependent records are append-only and are marked `stale` when a newer source revision is published. CAS checks prevent registering a dependent against an old source revision.
- Added the Web upload route and native Tauri command, neutral encoding/Unicode/cancellation/revision tests, and the neutral fixture manifest at `docs/rebuild-plan/fixtures/txt-ingestion-fixtures.json`.
- Hardened the existing fenced-template fixture parser for CRLF checkouts so the required workspace test remains reproducible on Windows.

## Validation evidence

Commands were run from `D:\workspace\reNovel`. The repository's available Rust toolchain is selected with `RENOVEL_RUST_TOOLCHAIN=stable-x86_64-pc-windows-msvc` where shown.

| Command | Exit | Status |
|---|---:|---|
| `RENOVEL_RUST_TOOLCHAIN=stable-x86_64-pc-windows-msvc node scripts/run-cargo.mjs fmt --all -- --check` | 0 | PASS |
| `RENOVEL_RUST_TOOLCHAIN=stable-x86_64-pc-windows-msvc node scripts/run-cargo.mjs check --workspace --all-targets` | 0 | PASS |
| `RENOVEL_RUST_TOOLCHAIN=stable-x86_64-pc-windows-msvc node scripts/run-cargo.mjs test --workspace --no-fail-fast` (after CRLF fixture repair) | 0 | PASS — 45 Rust tests plus doctests |
| `node scripts/run-cargo.mjs test --workspace --no-fail-fast` (before CRLF fixture repair) | 1 | FAIL — two pre-existing template fixture parses rejected CRLF fenced JSON; repaired in `crates/templates/src/lib.rs` |
| `node scripts/run-cargo.mjs test -p renovel-text --no-fail-fast` | 0 | PASS — 5 tests |
| `node scripts/run-cargo.mjs test -p renovel-storage --no-fail-fast` | 0 | PASS — 11 tests |
| `node scripts/run-cargo.mjs test -p runtime-core -p renovel-server --no-fail-fast` | 0 | PASS — 7 tests |
| `node scripts/run-cargo.mjs check -p renovel-native --all-targets` | 0 | PASS |
| `RENOVEL_RUST_TOOLCHAIN=stable-x86_64-pc-windows-msvc npm.cmd run lint` | 0 | PASS |
| `npm.cmd run typecheck` | 0 | PASS |
| `npm.cmd run test:contracts` before generated-file normalization | 1 | FAIL — Windows checkout had CRLF while generator emits LF |
| `npm.cmd run generate:contracts` then `npm.cmd run test:contracts` | 0 | PASS |
| `npm.cmd run build` | 0 | PASS — Rust server and Vite production build |
| `npm.cmd run test:unit` | 0 | PASS — Rust workspace and 4 UI tests |
| `npm.cmd run test:e2e` with repository default `C:\Users\Hi` cargo path | 1 | BLOCKED — configured path is absent on this machine |
| `CARGO=C:\Users\RondleLiu\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\cargo.exe RENOVEL_RUST_TOOLCHAIN=stable-x86_64-pc-windows-msvc npm.cmd run test:e2e` | 0 | PASS — loopback health smoke test |
| `cargo clippy --workspace --all-targets -- -D warnings` | 1 | BLOCKED — `cargo-clippy.exe` is not installed for the available stable toolchain |

`npm.cmd install --ignore-scripts --no-audit --no-fund` was required because the checkout had no `node_modules`; it changed no tracked package manifest.

## Migration and rollback

- Storage schema 3 adds nullable working-blob columns (backfilled from existing raw blobs) and `source_dependents`; schema 1/2 data remains readable. No source revision is rewritten.
- Rollback means selecting the previous source revision for a project and retaining all historical raw/working blobs. A failed publication or CAS conflict removes unreferenced blob rows/files and staging files; no source row becomes visible.

## Risks and unverified checks

- Automatic GB18030/Big5 detection is conservative. Ambiguous previews require a user encoding selection; explicit selection is always lossless.
- No power-loss hardware test, mobile picker test, or live provider/API call was run. Clippy remains unavailable until the matching Rust component is installed.
- The default E2E launcher path is machine-specific; the passing command uses the installed stable cargo executable explicitly.

## Scoped review

Reviewed the diff for raw-byte immutability, CRLF/whitespace/combining-mark/emoji preservation, CAS and stale-result isolation, cancellation before publication, size/empty/malformed handling, URI/path non-persistence, and host reuse of the shared service. No known PR-07 blocker remains.

## Next PR

PR-08 can consume `SourceRevision.working_blob_hash` and `read_source_revision_text` for chapter splitting and preview. It must bind every split revision to the current source revision and preserve the working text byte-for-byte.
