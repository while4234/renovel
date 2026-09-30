# PR-09 report · 六步工程创建向导

Status: completed locally; parent pipeline performs the authorized push.

## Change

- Added a schema-5 persisted wizard draft with six-step navigation, refresh recovery, parse metadata (title/author/encoding), automatic mode, bounded concurrency, and the 500–20,000 net-new character target.
- Added source staging for wizard uploads. Replacing a source advances the immutable source revision and clears the current split pointer; creation consumes the already-confirmed `SplitRevision` and never silently re-splits.
- Added an atomic project snapshot transaction. It verifies source/split CAS, model and template revisions, copies template content into a project snapshot, captures model configuration and wizard parameters, and uses a unique idempotency key so duplicate create requests return the original project.
- Added cleanup of hidden draft projects/source rows on cancellation or successful promotion, while retaining immutable source/split/template blobs. Invalid values, missing models/templates, stale previews, duplicate project names, and transaction errors publish no partial project snapshot.
- Added shared Web routes and aliases for draft save/recovery, source upload, validation, model/template listing and inline model creation, final creation, project reopen, and the split-workspace entry payload. Both hosts expose the wizard capability through `RuntimeService`.
- Replaced the placeholder project modal with the six-step responsive wizard. The model step can add a model inline and return to the same step; the final page shows file/encoding, split, model, template revision, concurrency, target, and execution/storage details before opening the frozen split workspace.

## Validation evidence

All commands ran from `D:\workspace\reNovel`; Rust commands used the configured stable MSVC toolchain through `node scripts/run-cargo.mjs`.

| Command | Exit | Result |
|---|---:|---|
| `node scripts/run-cargo.mjs fmt --all -- --check` | 0 | pass |
| `node scripts/run-cargo.mjs clippy --workspace --all-targets -- -D warnings` | 1 | unavailable: matching `cargo-clippy.exe` component is not installed |
| `node scripts/run-cargo.mjs test --workspace --no-fail-fast` | 0 | pass; wizard draft recovery, invalid/stale input, idempotency, snapshot isolation, route flow, and all prior workspace suites pass |
| `npm.cmd run lint` | 0 | pass |
| `npm.cmd run typecheck` | 0 | pass |
| `npm.cmd run test:contracts` | 0 | pass (included by lint) |
| `npm.cmd run build` | 0 | pass (Rust server and Vite UI) |
| `npm.cmd run test:unit` | 0 | pass (workspace Rust and UI unit tests) |
| `npm.cmd run test:e2e` | 0 | pass with the installed cargo path explicitly supplied; the first default-path attempt was unavailable because it referenced a non-existent `C:\Users\Hi` toolchain |
| Python Chromium responsive smoke at widths 390, 768, 1440 | 0 | pass; wizard is present with six progress steps at each width; screenshots kept under `.codex/tmp/pr09-responsive/` |

## Migration and rollback

Migration 5 adds `wizard_drafts`, hidden `wizard_sources`, and immutable `project_snapshots`. A failed creation transaction rolls back project/config/template snapshot rows; immutable source, split, and template blobs remain available for audit. Deleting a draft removes its hidden staging project/source and collects unreferenced blobs. To roll back behavior, keep the draft/source revisions and reopen an earlier project snapshot.

## Risks and skipped checks

- Workspace clippy remains unverified until the matching Rust component is installed on this machine.
- No paid provider calls, mobile simulators, or signed native release checks were run; all wizard fixtures use local neutral mock data.
- The browser smoke used the installed Chrome executable because the Playwright browser bundle was not installed; the three CSS breakpoints and six-step DOM were verified.

## Next dependency

PR-10 can consume the immutable `ProjectSnapshot` and enter the split workspace without repeating source splitting.
