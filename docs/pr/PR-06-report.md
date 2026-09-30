# PR-06 report: template CRUD and V1/V2 JSON migration

## Status

`completed` locally. The initial scoped commit is `c649175`; this follow-up
commit adds the atomic first-revision creation path. Both commits are local
only; the parent orchestrator must verify and push them to `github/main`.

## Implemented

- Added the `renovel-templates` crate and a typed V2 document model for the
  system prompt, independent summary prompt, identification categories,
  rewriting rules, stable category IDs, ordering/enabled state, and preserved
  extension fields.
- Added strict UTF-8/size/depth validation, forbidden prototype keys, duplicate
  category checks, and data-only risk isolation metadata. Imported prompt text
  is never evaluated or sent to a provider by this crate.
- Added V1 parsing with the required second JSON parse for
  `rewriteTemplate` and `identifyTemplate`; `breakthroughTemplate` maps to the
  system prompt and `summaryTemplate` remains independent.
- Added V2 and compatibility V1 export. V1 export re-serializes the nested
  objects as JSON strings and returns an explicit metadata-loss list.
- Added `TemplateManager` create, edit, summary update, duplicate, soft delete,
  restore, old-revision restore, project snapshot, export, and import operations.
  Import supports overwrite, rename with a unique suffix, and skip. Conflict
  matching uses the stable portable ID first and normalized name fallback.
- Extended storage with migration v2, external template IDs, soft deletion,
  append-only template revisions, revision reads, and immutable project
  snapshots. Existing snapshots continue to point at the old blob after a
  global template edit.
- Added an atomic storage operation for creating a template row and its first
  revision together, so a failed single-item import cannot expose a visible
  zero-revision template.

## Actual validation

Commands ran in Windows PowerShell with the installed stable MSVC Rust 1.97.1
toolchain.

| Command | Exit | Result |
| --- | ---: | --- |
| `cargo fmt --all` | 0 | PASS |
| `cargo test -p renovel-templates --no-fail-fast` | 0 | PASS; 7 tests and doctests |
| `cargo clippy -p renovel-templates --all-targets -- -D warnings` | 0 | PASS |
| `cargo test --workspace --exclude renovel-native --no-fail-fast` | 0 | PASS; all workspace crates including storage/templates |
| `cargo test --workspace --no-fail-fast` | 0 | PASS; all workspace crates including native and templates |
| `cargo test -p renovel-storage --no-fail-fast` | 0 | PASS; 10 storage tests and doctests after atomic-create follow-up |
| `cargo clippy -p renovel-storage -p renovel-templates --all-targets -- -D warnings` | 0 | PASS |
| `cargo fmt --all -- --check` | 0 | PASS |
| `cargo clippy --workspace --exclude renovel-native --all-targets -- -D warnings` | 0 | PASS |
| `npm.cmd run lint` | 0 | PASS; Rust formatting, UI typecheck, and contract checks |
| `npm.cmd run typecheck` | 0 | PASS |
| `npm.cmd run build` | 0 | PASS; server and Vite UI build |
| `npm.cmd run test:unit` | 0 | PASS; full Rust workspace (including native) and 4 UI tests |
| `npm.cmd run test:e2e` | 0 | PASS; existing loopback health smoke test |

The crate tests cover V2 fixture round-trip with extensions, V1 fixture
round-trip and summary retention, malformed nested JSON, all three conflict
strategies, stable-ID precedence, CAS revisions and restoration, project
snapshot isolation, soft delete/restore, and forbidden keys. No external real
template file was read;
the tests only use the neutral fixtures under `docs/rebuild-plan/fixtures`.

## Unverified / not run

- Browser UI flows and mobile platform builds were not run for this
  storage-focused PR. Native workspace unit tests passed in the installed MSVC
  environment; platform packaging remains outside this scoped change.
- Live model/API execution and provider credentials were not used.
- A power-loss crash test was not run; SQLite transaction ordering, immutable
  blobs, CAS conflicts, and backup-compatible migration behavior are covered by
  the existing storage tests.
- GitHub Actions remains externally failing on the existing Ubuntu Tauri GTK
  dependency (`glib-2.0`); this report does not claim CI green.

## Migration

Storage schema version 2 adds nullable `external_id` and `deleted_at` columns
to `templates`, a unique external-ID index, and the
`template_snapshots(project_id, template_id, template_revision, blob_hash)`
table. Opening a v1 database applies the numbered migration in one transaction.
No destructive downgrade was attempted. Existing template revisions and blobs
remain untouched.

## Rollback and recovery

Rollback is the scoped Git commit. A template delete is soft; restoring an old
revision appends a new revision, so old content and project snapshots remain
recoverable. If the migration fails, the transaction is rolled back and the
database is not advanced to schema version 2.

## Risks

- V1 cannot express V2 revision metadata, category enabled/order, or extension
  fields; the compatibility export reports those losses explicitly.
- Legacy files without a stable ID receive a generated portable ID on import;
  normalized name matching still makes subsequent imports deterministic for the
  same library entry.
- Risk flags are advisory isolation metadata, not a content classifier. They do
  not turn imported instructions into executable policy.

## Review result

Scoped review found no unresolved compile, formatting, clippy, migration, CAS,
or nested-JSON parsing issues. No unrelated host/UI/provider files were
changed.

## Next PR

PR-07 can build TXT ingestion and source revisions on the immutable blob and
CAS primitives added here and in PR-03.
