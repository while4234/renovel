# Project Handoff

Last updated: 2026-09-30 19:15 Asia/Shanghai
Project root: D:\renovel
Branch: main
Status: ready_for_review

## Current Goal
Rebuild the novel tool from the supplied Tauri/Rust contract through the serial PR pipeline.

## Current Position
PR-00 through PR-05 are implemented and locally committed. PR-04 adds host-independent provider protocol adapters, model discovery, revisioned provider CRUD, URL policy, cancellation, and fail-closed credential references. PR-05 adds the evidence-backed versioned capability registry, conservative unknown-model validation, parameter audits, mock connection-test records, and a passed-only verified model list; no push was performed by this child agent.

## Recent Actions
- Added reusable UI components for buttons, cards, fields, segmented controls, dialogs, tooltips, and loading/empty/error states.
- Added centralized light/dark/system design tokens, responsive desktop/tablet/mobile navigation, reduced-motion, and forced-colors rules.
- Preserved the shared `RuntimeResponse` fetch path and explicit runtime connection states.
- Added static UI baseline tests for tokens, responsive hooks, and accessible semantics.
- Recorded actual validation and browser limitations in `docs/pr/PR-02-report.md`.
- Added `renovel-domain` records and `renovel-storage` SQLite/blob repositories with append-only revisions, CAS, integrity checks, and backup/restore.
- Recorded PR-03 validation, migration/rollback, unverified items, and review in `docs/pr/PR-03-report.md`.
- Added `renovel-providers` with OpenAI Chat/Responses and Anthropic Messages adapters, safe route previews, paged model discovery, manual model fallback, SecretStore, and provider CRUD.
- Recorded PR-04 validation, migration/rollback, unverified platform/live API items, and review in `docs/pr/PR-04-report.md`.
- Added `renovel-capabilities` with exact baseline model profiles, distinct default/none semantics, temperature policy states, max-token/timeout validation, connection-test evidence, and verified-model separation.
- Recorded PR-05 validation, migration/rollback, native test blocker, unverified live API items, and review in `docs/pr/PR-05-report.md`.

## Changed / Relevant Files
- `apps/ui/src/App.tsx`: responsive workbench shell and runtime/project demo states.
- `apps/ui/src/components/ui.tsx`: reusable accessible UI primitives.
- `apps/ui/src/styles.css`: design tokens, themes, responsive rules, focus and status styles.
- `apps/ui/test/ui-baseline.test.mjs`: static baseline checks.
- `docs/pr/PR-02-report.md`: validation, unverified browser checks, migration, rollback, and review record.
- `crates/domain/src/lib.rs`: shared persistence-neutral entity records.
- `crates/storage/src/lib.rs`: SQLite schema, repositories, immutable SHA-256 blobs, CAS, backups, and tests.
- `docs/pr/PR-03-report.md`: PR-03 evidence and remaining risks.
- `crates/capabilities/src/lib.rs`: versioned model profiles and conservative parameter validation.
- `docs/pr/PR-05-report.md`: PR-05 evidence, migration, rollback, blockers, and review.

## Validation
- `npm.cmd run lint` -> PASS with the installed MSVC Rust toolchain bin on `PATH`.
- `npm.cmd run test:unit` -> PASS: 6 Rust tests and 4 UI tests.
- `npm.cmd run build` -> PASS: server and Vite production builds.
- `npm.cmd run test:e2e` -> PASS: loopback health smoke test.
- `cargo test -p renovel-providers --no-fail-fast` -> PASS: 6 protocol, pagination, error, URL, secret, and CRUD tests.
- `cargo test --workspace --exclude renovel-native --no-fail-fast` -> PASS; provider and existing crates.
- `cargo clippy -p renovel-providers --all-targets -- -D warnings` and workspace clippy -> PASS.
- `npm.cmd run build` -> PASS: server and Vite production builds.
- `npm.cmd --prefix apps/ui run test:unit` -> PASS: 4 UI tests.
- `npm.cmd run test:e2e` -> PASS: loopback health smoke test.
- `npm.cmd run test:unit` and full workspace test -> BLOCKED: Tauri `embed-resource` cannot discover `rustc.exe` in native build helper.
- `node scripts/run-cargo.mjs clippy --workspace --all-targets -- -D warnings` -> PASS.
- Browser screenshots and automated contrast measurement -> NOT RUN/UNVERIFIED because no browser executable or local Playwright package is available.
- `cargo test -p renovel-storage --no-fail-fast` -> PASS: 10/10 storage tests.
- `cargo test --workspace --no-fail-fast` -> PASS.
- `cargo clippy --workspace --all-targets -- -D warnings` -> PASS.
- `npm.cmd run lint` / `npm.cmd run test:unit` / `npm.cmd run build` / `npm.cmd run test:e2e` -> PASS.
- PR-05 `cargo test -p renovel-capabilities --no-fail-fast` -> PASS: 7 tests.
- PR-05 `cargo clippy -p renovel-capabilities --all-targets -- -D warnings` -> PASS.
- PR-05 `cargo test --workspace --exclude renovel-native --no-fail-fast` -> PASS; root `npm.cmd run test:unit` remains BLOCKED by native `embed-resource` rustc discovery (exit 101).

## Blockers / Risks
- No browser runner is available for screenshot and interactive focus verification; this remains a PR-02 limitation.
- No real power-loss crash test was run; PR-03 covers transactional ordering, integrity checks, and backup/restore.
- Tauri CLI, Android SDK/ADB, and Xcode/iOS remain later platform concerns.
- Platform OS keychain persistence and live provider API smoke tests remain unverified by design.
- The capability registry uses the contract baseline sources dated 2026-09-30; live model endpoints, SDK versions, and third-party gateway mappings remain unverified.

## Next Steps
1. Parent agent verifies the scoped PR-05 commit and worktree.
2. Continue with PR-06 template CRUD/import/export only after PR-05 is accepted.

## Notes For Next Session
- Use the centralized CSS custom properties for later screens; avoid reintroducing one-off colors.
- The modal follows normal focus order but does not yet implement a dedicated focus trap.
- Workspace Cargo checks require `C:\Users\Hi\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin` in `PATH` for this PowerShell session.
- `PlatformSecretStore` is intentionally process-scoped until native credential plugins are implemented; it never falls back to plaintext disk storage.
