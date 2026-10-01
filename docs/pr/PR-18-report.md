# PR-18 report — partial export, destination handling, and same-range statistics

Status: completed locally; the parent pipeline owns scoped review and any authorized push.

## Delivered

- Added immutable `ExportSnapshot` records bound to the current source and split revisions. Every chapter records whether the export selected a rewrite revision or original fallback, quality/status metadata, text hashes, summary/scene evidence, and a user-facing warning when a candidate is failed, skipped, short, or stale.
- Added full-book export with original fallback and selected-chapter export. Selected exports retain only the selected chapter range plus necessary volume nodes; both modes retain a frozen same-scope original baseline so a 12,000 → 15,000 selection reports +3,000 while a 40,000 → 43,000 full export reports the same +3,000.
- Added merged UTF-8 TXT, per-chapter stored ZIP, partial summary Markdown, and summary JSON artifacts. Preview, manifest, and browser/native files render from the same snapshot and use SHA-256/byte-length metadata.
- Added additive storage migration 12 and append-only snapshot reads/listing with source/project/split compare-and-swap checks. Persisted snapshots remain renderable after later source or rewrite task completion.
- Added native-directory writes with create-new temporary files, flush/sync, safe rename, conflict fail/increment policies, path-component validation, cleanup on failure, and explicit cancellation/permission/full/name-collision errors. Web routes always use browser downloads and state that the browser controls the client download directory; they never write a server path.
- Added shared Rust/JSON/TypeScript contracts, HTTP preview/create/snapshot routes, Tauri command boundaries, runtime capabilities, and a sixth UI export stage with partial-selection, format, warning, statistic, and browser-download controls.

## Focused evidence

- `crates/application/src/export.rs` tests cover selected/full arithmetic, zero-baseline percentage handling, original fallback and persistence, immutable snapshots after a later source revision, preview/file hash parity, browser destination wording, directory cancellation, path traversal, conflict increment, conflict fail preserving existing files, and temporary-file absence after a rejected collision.
- Storage migration and append-only snapshot APIs validate project ownership and current source/split revisions. Snapshot reads recompute the snapshot hash, source hash, and per-chapter original/output hashes before rendering.
- Summary selection is source/split/hash bound; an older project summary is not silently included in a newer export.

## Validation

| Command | Exit | Result |
| --- | ---: | --- |
| cargo fmt --all -- --check | 0 | PASS |
| cargo clippy --workspace --all-targets -- -D warnings | 0 | PASS |
| cargo test --workspace --no-fail-fast | 0 | PASS (workspace crates; runtime-core 57, storage 28, server 11 focused tests) |
| cargo test -p runtime-core export::tests | 0 | PASS (7 export tests) |
| npm.cmd run lint | 0 | PASS |
| npm.cmd run typecheck | 0 | PASS |
| npm.cmd run test:contracts | 0 | PASS |
| npm.cmd run build | 0 | PASS (server and Vite production build) |
| npm.cmd run test:unit | 0 | PASS (workspace Rust tests plus 7 UI tests) |
| npm.cmd run test:e2e | 1 | EXPECTED ENVIRONMENT FAILURE: repository script resolves unavailable `C:\Users\Hi\\.rustup\\toolchains\\stable-x86_64-pc-windows-msvc\\bin\\cargo.exe` |
| configured E2E with `CARGO=C:\Users\RondleLiu\\.cargo\\bin\\cargo.exe` and `RENOVEL_RUST_TOOLCHAIN=stable-x86_64-pc-windows-msvc` | 0 | PASS |
| git diff --check | 0 | PASS |

## Data and rollback

Migration 12 is additive. Export records keep immutable text and source decisions while normal project/source/rewrite history remains untouched. A failed directory write removes only its temporary file; existing outputs and the persisted snapshot remain available for retry. No history rewrite, push, merge, or deployment was performed.

## Risks and scope

- The native Tauri shell still constructs `RuntimeService::new(HostKind::Native)` without persistent storage in the existing scaffold, so its new export commands return a configured-storage error until later desktop bootstrapping supplies storage. The command and shared use-case boundary are present and compile-tested.
- Default E2E remains dependent on the repository's unavailable `C:\Users\Hi` Cargo path; the installed Cargo override passes the same health check.
- No real provider, credential, paid API, external network generation, or user novel was used.
