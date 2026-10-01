# PR-17 report — project settings, invalidation preview, and shared operation locks

Status: completed locally; the parent pipeline owns scoped review and any authorized push.

## Delivered

- Added immutable project settings copies with Basic, AI, strategy, and config JSON groups, append-only settings revisions, compare-and-swap saves, project isolation, and shared Rust/TypeScript DTOs.
- Added a field-level impact preview and invalidation matrix. Timeout/concurrency edits preserve derived results, target/tolerance edits recalculate quality only, and source, template, prompt, identification, category, rewrite, and unknown AI/config changes report their downstream scopes with affected chapter/result counts.
- Added one database operation lock per project. Pipeline runs, summary processing and single-chapter regeneration, rewrite publication/retries, source/split/name/settings/global-config writes share the same lock boundary. Lock responses retain kind, reason, and affected chapter counts.
- Added settings HTTP routes and Tauri commands, conflict responses for lock/CAS errors, and a project settings panel with debounced pre-save preview and disabled save state while locked.
- Added source replacement and re-split confirmation copy. Source and split revisions stay append-only; failed or stale previews cannot publish against a different source revision.
- Added global provider/config storage that accepts only JSON credential references and rejects raw API keys, tokens, secrets, passwords, malformed JSON, and writes while any project operation is active.
- Quality-only invalidation marks current rewrite candidates stale and excludes them from current rewrite reads while retaining immutable history, so a new export path cannot select stale output by default.

## Focused evidence

- crates/storage tests cover migration 11, isolated project copies, CAS conflict, active summary and explicit operation lock rejection, global raw-credential rejection, stale quality output exclusion, and append-only history.
- crates/application tests cover target-only quality invalidation and every dependency class in the field matrix.
- apps/server tests cover settings GET, impact preview, lock reason/count in a 409 response, successful save after release, and stale CAS rejection. Existing pipeline, summary, split, source, wizard, and workspace route tests remain green.
- UI source and CSS include settings lock/impact states, project-copy wording, replacement confirmation, re-split confirmation, responsive JSON editors, and explicit affected scope.

## Validation

| Command | Exit | Result |
| --- | ---: | --- |
| cargo fmt --all -- --check | 0 | PASS |
| cargo clippy --workspace --all-targets -- -D warnings | 0 | PASS |
| cargo test --workspace --no-fail-fast | 0 | PASS (all workspace crates; runtime-core 52, storage 28, server 11 focused tests) |
| cargo test -p renovel-storage --lib | 0 | PASS (28 tests) |
| cargo test -p runtime-core --lib | 0 | PASS (52 tests) |
| cargo test -p renovel-server --lib | 0 | PASS (11 tests) |
| npm.cmd run lint | 0 | PASS |
| npm.cmd run typecheck | 0 | PASS |
| npm.cmd run test:contracts | 0 | PASS |
| npm.cmd run build | 0 | PASS |
| npm.cmd run test:unit | 0 | PASS (7 UI tests plus workspace Rust tests) |
| npm.cmd run test:e2e | 1 | EXPECTED ENVIRONMENT FAILURE: repository script resolves unavailable C:\Users\Hi\\.rustup\\toolchains\\stable-x86_64-pc-windows-msvc\\bin\\cargo.exe |
| configured E2E with CARGO=C:\Users\RondleLiu\\.cargo\\bin\\cargo.exe and RENOVEL_RUST_TOOLCHAIN=stable-x86_64-pc-windows-msvc | 0 | PASS |
| git diff --check | 0 | PASS |

## Data and rollback

Migration 11 is additive. Settings revisions, invalidations, operation locks, and global config are independent tables. To roll back behavior, stop active operations, keep the append-only revisions and historical derived rows, and restore a previous settings revision or rewrite pointer through existing storage APIs. No history rewrite or destructive deletion is used.

## Risks and scope

- The native Tauri shell remains the existing scaffold and constructs RuntimeService::new(HostKind::Native) without persistent storage; the commands use the shared settings service boundary and return a configured-storage error until later desktop bootstrapping wires storage.
- PR-18 export is out of scope. Current rewrite reads filter quality-stale candidates, and all historical candidates remain inspectable.
- No real provider, credential, paid API, external network generation, or user novel was used.
