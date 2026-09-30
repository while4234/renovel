# PR-03 report: domain entities and durable storage

## Status

`completed` locally. Commit is created on `main`; no remote push was performed by this child agent.

## Implemented

- Added `renovel-domain` with serializable `Project`, `Source`, `SourceRevision`, `Template`, `TemplateRevision`, `Model`, `Run`, `Job`, and `ResultRecord` records.
- Added host-independent `renovel-storage` with SQLite migrations, foreign keys, WAL, busy timeout, unique constraints, and a schema migration table.
- Added append-only source/template revisions. Source publication uses an expected revision compare-and-swap; stale writers receive `CasConflict` and old source blobs remain readable.
- Added SHA-256 addressed immutable blobs. Blob files are written to a staging file, flushed, atomically renamed, and verified before database metadata is committed. Existing blobs are deduplicated and integrity checked.
- Added database/blob backup and restore using SQLite's backup API plus a blob directory copy.
- Added an integrity scan that detects missing or modified files referenced by the database.
- Kept API credentials, scheduling, providers, UI access to SQLite, and pipeline behavior out of this PR.

## Tests and commands

All commands below ran in `D:\renovel` with the stable MSVC toolchain at `C:\Users\Hi\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin`.

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | PASS |
| `cargo clippy --workspace --all-targets -- -D warnings` | PASS |
| `cargo test --workspace --no-fail-fast` | PASS; 10 storage tests plus existing workspace tests |
| `cargo test -p renovel-storage --no-fail-fast` | PASS; 10/10 |
| `npm.cmd run lint` | PASS |
| `npm.cmd run test:unit` | PASS |
| `npm.cmd run build` | PASS |
| `npm.cmd run test:e2e` | PASS (existing loopback smoke test) |

Storage tests cover:

- empty database migration and close/reopen;
- foreign-key and unique constraints;
- SHA-256 deduplication and immutable content reads;
- missing referenced blob detection;
- source append-only behavior and stale CAS rejection;
- concurrent source append with exactly one winner;
- backup/restore including blob files;
- failed blob-root publication and no usable storage initialization;
- result publication requiring an existing job;
- `Send + Sync` suitability for host state.

## Migration, rollback, and recovery

- Schema version is currently `1` and is recorded in `schema_migrations`.
- Opening a database with a newer schema version returns `UnsupportedSchemaVersion`; no downgrade is attempted.
- `Storage::backup_to` should be called before future destructive migrations. `Storage::restore_from` restores both the SQLite file and immutable blob directory.
- A blob can remain orphaned after a process crash between atomic file publication and transaction commit. It is never referenced until the transaction commits and can be garbage-collected later.
- Source text is never updated in place. A replacement is an appended `SourceRevision`; the previous revision remains available.

## Unverified / risks

- No real crash-kill or power-loss test was run; recovery is covered by transactional ordering and backup tests.
- No mobile, Tauri GUI, or multi-process host run was performed in this PR.
- The current migration is intentionally a single baseline; later PRs must add numbered migrations and preserve the no-downgrade behavior.
- Blob garbage collection is deferred until reference counting and export retention rules are defined by later PRs.

## Review result

Scoped review found no unresolved correctness, safety, or lint issues. The storage crate has no Tauri, HTTP, provider, or UI dependency and is reusable by both hosts.

## Next PR

PR-04 may build provider adapters on top of these persisted entities. It must keep credentials outside business tables and preserve source/blob revision snapshots.
